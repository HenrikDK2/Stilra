//! Named pipe rendezvous between the harness and a process in the sandbox.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use stilra_sys::{event::Timer, syscall::O_NONBLOCK};

const STEP: Duration = Duration::from_secs(10);

/// A named pipe the harness and a sandbox process rendezvous on.
pub struct Fifo(PathBuf);

impl Fifo {
    pub fn create(path: &Path) -> io::Result<Self> {
        let status = Command::new("mkfifo").arg(path).status()?;

        if !status.success() {
            return Err(io::Error::other(format!("mkfifo {}", path.display())));
        }

        Ok(Self(path.to_owned()))
    }

    pub fn read(&self) -> io::Result<String> {
        self.read_until(stilra_sys::time::instant() + STEP)
    }

    fn read_until(&self, end: Instant) -> io::Result<String> {
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK)
            .open(&self.0)?;
        let mut bytes = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            match file.read(&mut chunk) {
                Ok(0) if !bytes.is_empty() => {
                    return String::from_utf8(bytes).map_err(io::Error::other);
                }
                Ok(0) => pause(end)?,
                Ok(n) => {
                    bytes.extend_from_slice(&chunk[..n]);
                    remaining(end)?;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => pause(end)?,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn write(&self, text: &str) -> io::Result<()> {
        self.write_until(text, stilra_sys::time::instant() + STEP)
    }

    fn write_until(&self, text: &str, end: Instant) -> io::Result<()> {
        let mut writer = loop {
            match fs::OpenOptions::new()
                .write(true)
                .custom_flags(O_NONBLOCK)
                .open(&self.0)
            {
                Ok(file) => break file,
                Err(e) if e.raw_os_error() == Some(6) => pause(end)?, // ENXIO: no reader yet
                Err(e) => return Err(e),
            }
        };

        let mut bytes = text.as_bytes();
        while !bytes.is_empty() {
            remaining(end)?;
            match writer.write(bytes) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => pause(end)?,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

fn remaining(end: Instant) -> io::Result<Duration> {
    end.checked_duration_since(stilra_sys::time::instant())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

fn pause(end: Instant) -> io::Result<()> {
    Timer::sleep(remaining(end)?.min(Duration::from_millis(2)))
}

#[test]
fn timeout_leaves_no_reader_or_writer() {
    let root = stilra_test::Sandbox::new("fifo");
    let fifo = Fifo::create(&root.join("pipe")).unwrap();
    assert_eq!(
        fifo.read_until(stilra_sys::time::instant())
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(
        fifo.write_until("late", stilra_sys::time::instant())
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
}
