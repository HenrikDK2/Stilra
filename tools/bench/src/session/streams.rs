//! Nonblocking startup streams; successful sessions replay stderr before its live stream.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Chain, Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Stdio;

pub(super) const TAIL_BYTES: usize = 32 * 1024;
const LINE_BYTES: usize = 64 * 1024;
const READS_PER_POLL: usize = 64;
pub type LogReader = BufReader<Chain<File, UnixStream>>;

fn channel() -> io::Result<(UnixStream, Stdio)> {
    let (reader, writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    Ok((reader, Stdio::from(OwnedFd::from(writer))))
}

pub(super) struct Streams {
    pub stdout: Output,
    pub stderr: Log,
}

impl Streams {
    pub fn new(path: &Path) -> io::Result<(Self, [Stdio; 3])> {
        let (output, stdout) = channel()?;
        let (error, stderr) = channel()?;
        let saved = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path.join("wm-startup.stderr"))?;
        Ok((
            Self {
                stdout: Output {
                    reader: BufReader::new(output),
                    line: Vec::new(),
                    tail: Vec::new(),
                },
                stderr: Log {
                    stream: error,
                    saved,
                    closed: false,
                },
            },
            [Stdio::inherit(), stdout, stderr],
        ))
    }

    pub fn finish(self) -> io::Result<(BufReader<UnixStream>, LogReader)> {
        self.stdout.reader.get_ref().set_nonblocking(false)?;
        Ok((self.stdout.reader, self.stderr.finish()?))
    }
}

pub(super) struct Output {
    reader: BufReader<UnixStream>,
    line: Vec<u8>,
    tail: Vec<u8>,
}

impl Output {
    /// Keep a partial line across WouldBlock; cap each poll so stderr cannot be starved.
    pub fn ready(&mut self) -> Result<bool, String> {
        for _ in 0..READS_PER_POLL {
            let left = LINE_BYTES.saturating_sub(self.line.len()) + 1;
            let result = self
                .reader
                .by_ref()
                .take(left as u64)
                .read_until(b'\n', &mut self.line);
            if self.line.len() > LINE_BYTES {
                return Err("wm startup stdout line exceeds 65536 bytes".into());
            }
            match result {
                Ok(0) if self.line.is_empty() => return Err("EOF waiting for \"wm-test\"".into()),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(format!("read wm stdout: {error}")),
                Ok(_) => {}
            }
            if self
                .line
                .windows(b"wm-test".len())
                .any(|part| part == b"wm-test")
            {
                return if self.line == b"wm-test\n" {
                    Ok(true)
                } else {
                    Err(format!(
                        "unexpected wm startup line {:?}",
                        String::from_utf8_lossy(&self.line)
                    ))
                };
            }
            self.tail.extend_from_slice(&self.line);
            self.tail
                .drain(..self.tail.len().saturating_sub(TAIL_BYTES));
            self.line.clear();
        }
        Ok(false)
    }

    pub fn tail(&self) -> String {
        let bytes: Vec<_> = self.tail.iter().chain(&self.line).copied().collect();
        String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(TAIL_BYTES)..]).into_owned()
    }
}

pub(super) struct Log {
    stream: UnixStream,
    saved: File,
    pub closed: bool,
}

impl Log {
    /// Save the complete prefix on disk so startup events still reach successful borrowers.
    pub fn drain(&mut self) -> io::Result<()> {
        let mut bytes = [0; 4096];
        for _ in 0..READS_PER_POLL {
            match self.stream.read(&mut bytes) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(count) => self.saved.write_all(&bytes[..count])?,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub fn tail(&mut self) -> io::Result<String> {
        let length = self.saved.metadata()?.len().min(TAIL_BYTES as u64);
        self.saved.seek(SeekFrom::End(-(length as i64)))?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut self.saved)
            .take(length)
            .read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn finish(mut self) -> io::Result<LogReader> {
        self.saved.rewind()?;
        self.stream.set_nonblocking(false)?;
        Ok(BufReader::new(self.saved.chain(self.stream)))
    }
}
