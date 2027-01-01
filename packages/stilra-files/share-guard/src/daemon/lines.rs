//! Non-blocking line reader for long-lived child stdout pipes (`ip monitor`, `journalctl`).
use std::{
    fs::File,
    io::{self, Read},
    process::{Child, Stdio},
};
use stilra_sys::event::Signals;

use crate::tools;

/// Upper bound on bytes drained from a child stdout pipe per epoll wakeup.
const MAX_READ_PER_WAKE: usize = 256 * 1024;
/// Upper bound on an incomplete line kept between wakes.
const MAX_PENDING_BYTES: usize = 1 << 20;

/// A child whose stdout is read line by line without blocking.
pub(super) struct Lines {
    _child: Child,
    pub(super) out: File,
    pending: PendingLines,
}

impl Lines {
    pub(super) fn spawn(path: Option<&str>, args: &[&str], signals: &Signals) -> io::Result<Self> {
        let mut command = tools::command(path)?;
        command.args(args).stdout(Stdio::piped());
        signals.restore_in_child(&mut command);
        let mut child = command.spawn()?;
        let out = File::from(std::os::fd::OwnedFd::from(
            child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?,
        ));
        stilra_sys::inherit::nonblocking(&out)?;
        Ok(Self {
            _child: child,
            out,
            pending: PendingLines::default(),
        })
    }

    pub(super) fn read(&mut self) -> io::Result<LineBatch> {
        self.pending.read(&mut self.out)
    }
}

pub(super) struct LineBatch {
    pub(super) lines: Vec<Vec<u8>>,
    pub(super) closed: bool,
}

#[derive(Default)]
pub(super) struct PendingLines {
    bytes: Vec<u8>,
    discarding: bool,
}

impl PendingLines {
    /// Keep the complete lines even when the pipe closes during this read.
    pub(super) fn read(&mut self, stream: &mut impl Read) -> io::Result<LineBatch> {
        let mut buffer = [0; 16 * 1024];
        let mut read_bytes = 0;
        let mut closed = false;
        while read_bytes < MAX_READ_PER_WAKE && self.bytes.len() < MAX_PENDING_BYTES {
            let max_chunk = (MAX_READ_PER_WAKE - read_bytes)
                .min(MAX_PENDING_BYTES - self.bytes.len())
                .min(buffer.len());
            match stream.read(&mut buffer[..max_chunk]) {
                Ok(0) => {
                    closed = true;
                    break;
                }
                Ok(n) => {
                    read_bytes += n;
                    self.bytes.extend_from_slice(&buffer[..n]);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }

        Ok(LineBatch {
            lines: self.take_lines(),
            closed,
        })
    }

    /// Keep a partial record across wakes, except after the length limit.
    /// An oversized record is skipped through its terminating newline.
    fn take_lines(&mut self) -> Vec<Vec<u8>> {
        let mut lines = Vec::new();
        let mut start = 0;
        if self.discarding {
            let Some(newline) = self.bytes.iter().position(|&b| b == b'\n') else {
                self.bytes.clear();
                return lines;
            };

            start = newline + 1;
            self.discarding = false;
        }

        while let Some(rel) = self.bytes[start..].iter().position(|&b| b == b'\n') {
            let end = start + rel + 1;
            lines.push(self.bytes[start..end].to_vec());
            start = end;
        }

        if start > 0 {
            self.bytes.drain(..start);
        }

        if self.bytes.len() >= MAX_PENDING_BYTES {
            self.bytes.clear();
            self.discarding = true;
        }

        lines
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn take_lines_drains_complete_lines_and_drops_oversized_partial() {
        let mut pending = PendingLines {
            bytes: b"first\nsecond\npartial".to_vec(),
            ..Default::default()
        };
        let lines = pending.take_lines();
        assert_eq!(lines, vec![b"first\n".to_vec(), b"second\n".to_vec()]);
        assert_eq!(pending.bytes, b"partial");

        for size in [MAX_PENDING_BYTES, MAX_PENDING_BYTES + 1] {
            let mut pending = PendingLines {
                bytes: vec![b'x'; size],
                ..Default::default()
            };
            assert!(pending.take_lines().is_empty());
            assert!(pending.bytes.is_empty());
        }
    }

    #[test]
    fn oversized_record_is_discarded_through_its_newline() {
        let mut pending = PendingLines::default();
        let oversized = vec![b'x'; MAX_PENDING_BYTES];
        let mut stream = oversized.as_slice();
        for _ in 0..MAX_PENDING_BYTES.div_ceil(MAX_READ_PER_WAKE) {
            assert!(pending.read(&mut stream).unwrap().lines.is_empty());
        }

        let next = b"oversized record tail\nnext record\n";
        // Keep the stream open after the next record, as with a following journal.
        let mut stream = next.as_slice().chain(io::repeat(b'y'));
        let lines = pending.read(&mut stream).unwrap().lines;
        assert_eq!(lines, vec![b"next record\n".to_vec()]);
    }
}
