//! A `stop` client of the collector: it asks for the stop at once and may send the workload
//! description a little later, while the collector finalizes the capture.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

/// How long finalization waits for a client still typing its workload description.
const WORKLOAD_WAIT: Duration = Duration::from_secs(300);

pub struct Stop {
    client: UnixStream,
    /// Bytes after `stop` that arrived with it.
    rest: Vec<u8>,
}

impl Stop {
    /// `Some` when `command` is a stop request (`stop`, optionally followed by a line).
    pub fn parse(command: &[u8], client: UnixStream) -> Option<Self> {
        let rest = command.strip_prefix(b"stop")?;

        Some(Self {
            client,
            rest: rest.to_vec(),
        })
    }

    /// The description the client sent, once it closed its side; `None` when it sent none.
    pub fn workload(&mut self) -> Option<String> {
        const MAX_WORKLOAD: u64 = 16 * 1024;
        let _ = self.client.set_read_timeout(Some(WORKLOAD_WAIT));
        // A timeout or reset keeps whatever arrived.
        let _ = (&self.client)
            .take(MAX_WORKLOAD)
            .read_to_end(&mut self.rest);

        crate::workload::clean(&String::from_utf8_lossy(&self.rest))
    }

    /// Answer the client with the finished capture directory.
    pub fn reply(mut self, directory: &Path) {
        let mut reply = directory.as_os_str().as_encoded_bytes().to_vec();
        reply.push(b'\n');
        let _ = self.client.write_all(&reply);
    }
}

#[cfg(test)]
mod tests {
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
