//! A `stop` client of the collector: it asks for the stop at once and may send the workload
//! description a little later, while the collector finalizes the capture.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// How long finalization waits for a client still typing its workload description.
const WORKLOAD_WAIT: Duration = Duration::from_secs(300);

fn command_line(client: &mut UnixStream) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let deadline = crate::host::deadline_ns(Duration::from_secs(1));
    for _ in 0..256 {
        let left = deadline.saturating_sub(stilra_sys::time::monotonic_ns());
        if left == 0 {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "collector command timed out",
            ));
        }

        client.set_read_timeout(Some(Duration::from_nanos(left)))?;
        let mut byte = [0];
        if client.read(&mut byte)? == 0 {
            break;
        }

        line.push(byte[0]);
        if byte[0] == b'\n' {
            return Ok(line);
        }
    }

    Err(io::Error::other(
        "missing or oversized collector command line",
    ))
}

/// Serve one control client; returns it when it asked to stop.
pub(super) fn serve(mut client: UnixStream, directory: &Path) -> io::Result<Option<Stop>> {
    client.set_write_timeout(Some(Duration::from_secs(1)))?;
    let command = command_line(&mut client)?;
    match command.as_slice() {
        b"stop\n" => return Ok(Stop::parse(&command, client)),
        b"status\n" => {
            client.write_all(directory.as_os_str().as_encoded_bytes())?;
            client.write_all(b"\n")?;
        }
        _ => client.write_all(b"error unknown command\n")?,
    }
    Ok(None)
}

pub struct Stop {
    client: UnixStream,
    /// Bytes after `stop` that arrived with it.
    rest: Vec<u8>,
}

impl Stop {
    /// `Some` when `command` is a stop request (`stop`, optionally followed by a line).
    pub fn parse(command: &[u8], client: UnixStream) -> Option<Self> {
        let rest = command.strip_prefix(b"stop")?;
        if !rest.is_empty() && !rest.starts_with(b"\n") {
            return None;
        }

        Some(Self {
            client,
            rest: rest.to_vec(),
        })
    }

    /// The description the client sent, once it closed its side; `None` when it sent none.
    pub fn workload(&mut self) -> Option<String> {
        const MAX_WORKLOAD: u64 = 16 * 1024;
        if let Err(error) = self.client.set_read_timeout(Some(WORKLOAD_WAIT)) {
            eprintln!("workload read timeout setup failed: {error}");
            return None;
        }

        if let Err(error) = (&self.client)
            .take(MAX_WORKLOAD + 1)
            .read_to_end(&mut self.rest)
        {
            eprintln!("incomplete workload description: {error}");
            return None;
        }

        if self.rest.len() > MAX_WORKLOAD as usize + 1 {
            eprintln!("workload description exceeds {MAX_WORKLOAD} bytes");
            return None;
        }

        crate::workload::clean(&String::from_utf8_lossy(&self.rest))
    }

    /// Answer the client with the finished capture directory.
    pub fn reply(mut self, directory: &Path) {
        let mut reply = directory.as_os_str().as_encoded_bytes().to_vec();
        reply.push(b'\n');
        if let Err(error) = self.client.write_all(&reply) {
            eprintln!("stop reply failed: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::Stop;
    use std::io::Write;
    use std::os::unix::net::UnixStream;

    #[test]
    fn the_workload_follows_the_stop_line() {
        let (mut peer, ours) = UnixStream::pair().unwrap();
        // The first read held `stop\nten`; the rest comes later.
        peer.write_all(b" tabs and a video\n").unwrap();
        drop(peer);

        let mut stop = Stop::parse(b"stop\nten", ours).unwrap();
        assert_eq!(stop.workload().as_deref(), Some("ten tabs and a video"));
    }

    #[test]
    fn a_bare_stop_has_no_workload_and_other_commands_are_not_stops() {
        let (peer, ours) = UnixStream::pair().unwrap();
        drop(peer);
        assert_eq!(Stop::parse(b"stop", ours).unwrap().workload(), None);
        let (_peer, ours) = UnixStream::pair().unwrap();
        assert!(Stop::parse(b"status", ours).is_none());
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn rejects_stop_prefix_and_accepts_fragmented_line() {
    let (mut peer, mut ours) = UnixStream::pair().unwrap();
    assert!(Stop::parse(b"stopper\n", ours.try_clone().unwrap()).is_none());
    peer.write_all(b"st").unwrap();
    peer.write_all(b"op\nnext").unwrap();
    drop(peer);
    let line = command_line(&mut ours).unwrap();
    assert_eq!(line, b"stop\n");
    assert_eq!(
        Stop::parse(&line, ours).unwrap().workload().as_deref(),
        Some("next")
    );
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn oversized_description_does_not_save_a_prefix() {
    let (client, peer) = UnixStream::pair().unwrap();
    let mut stop =
        Stop::parse(&[b"stop\n".as_slice(), &vec![b'a'; 16385]].concat(), client).unwrap();
    drop(peer);
    assert!(stop.workload().is_none());
}
