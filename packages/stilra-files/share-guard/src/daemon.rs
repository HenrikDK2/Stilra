//! The root service. It sleeps in epoll on the system bus (NetworkManager),
//! `ip monitor` (links, addresses, neighbours), the journal (Samba's sign-in
//! audit), connection-check notices, ZeroTier's saved network configurations,
//! signals and the answers of name lookups and router proofs. Timers retry
//! failed updates and refresh router proofs when needed.
mod aging;
mod disk;
mod jobs;
mod naming;
mod observe;
mod probe;
mod react;
mod recording;
mod refusals;
mod retry;
mod sightings;
mod state;
mod trusting;
mod zerotier_files;

use std::{
    fs::File,
    io::{self, Read},
    os::fd::AsFd,
    process::{Child, Stdio},
};
use stilra_share_guard::{
    audit,
    firewall::{self, Backend},
    refusal,
};
use stilra_sys::event::{Poll, Signals};

use super::{check_notice, tools};
use state::Guard;

const BUS: u64 = 1;
const MONITOR: u64 = 2;
const JOURNAL: u64 = 3;
const SIGNAL: u64 = 4;
const STOP: u64 = 5;
const ZEROTIER: u64 = 6;
const NAMES: u64 = 7;
const PROBES: u64 = 8;
const RETRY: u64 = 9;
const PROBE_RETRY: u64 = 10;
const CHECK_NOTICE: u64 = 11;
const SIGUSR1: u32 = 10;

/// Empty every set; nothing shared means nothing allowed.
pub fn close(backend: Backend) -> io::Result<()> {
    let _ = std::fs::remove_file(stilra_share_guard::runtime::ALLOWED);
    if !std::fs::read_to_string(stilra_share_guard::runtime::WSDD)
        .unwrap_or_default()
        .is_empty()
    {
        let _ = std::fs::write(stilra_share_guard::runtime::WSDD, "");
    }
    // Owners stop seeing networks: nothing is reachable any more.
    let _ = std::fs::remove_file(stilra_samba_admin::reach::REACH);
    let _ = stilra_samba_admin::view::publish();
    apply(
        backend,
        &firewall::script(backend, &[], &[], &Default::default()),
    )
}

pub fn apply(backend: Backend, script: &str) -> io::Result<()> {
    match backend {
        Backend::Nftables => tools::feed(option_env!("STILRA_NFT"), &["-f", "-"], script),
        Backend::Iptables => {
            tools::feed(option_env!("STILRA_IPSET"), &["-exist", "restore"], script)
        }
    }
}

/// A child whose stdout is read line by line without blocking.
struct Lines {
    _child: Child,
    out: File,
    pending: PendingLines,
}

/// Upper bound on bytes drained from a child stdout pipe per epoll wakeup.
const MAX_READ_PER_WAKE: usize = 256 * 1024;
/// Upper bound on an incomplete line kept between wakes.
const MAX_PENDING_BYTES: usize = 1 << 20;

impl Lines {
    fn spawn(path: Option<&str>, args: &[&str], signals: &Signals) -> io::Result<Self> {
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

    fn read(&mut self) -> io::Result<LineBatch> {
        self.pending.read(&mut self.out)
    }
}

struct LineBatch {
    lines: Vec<Vec<u8>>,
    closed: bool,
}

#[derive(Default)]
struct PendingLines {
    bytes: Vec<u8>,
    discarding: bool,
}

impl PendingLines {
    /// Keep the complete lines even when the pipe closes during this read.
    fn read(&mut self, stream: &mut impl Read) -> io::Result<LineBatch> {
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

pub fn run(backend: Backend) -> io::Result<()> {
    let mut signals = Signals::new()?;
    let poll = Poll::new()?;
    let mut guard = Guard::start(backend)?;
    let notices = check_notice::listen()?;
    let mut monitor = Lines::spawn(
        option_env!("STILRA_IP"),
        &["-o", "monitor", "link", "address", "neigh"],
        &signals,
    )?;
    // Let journalctl keep unrelated Samba and kernel records off the guard's
    // pipe. The parsers still authenticate and validate the matching records.
    let messages = format!("{}|^{}", audit::AUTHENTICATION_FILTER, refusal::PREFIX);
    let mut journal = Lines::spawn(
        option_env!("STILRA_JOURNALCTL"),
        &[
            "--follow",
            "--output=json",
            "--lines=0",
            "--no-pager",
            "--case-sensitive=yes",
            "--grep",
            &messages,
            "_SYSTEMD_UNIT=samba-smbd.service",
            // The firewall's refusals (stilra_share_guard::refusal).
            "+",
            "_TRANSPORT=kernel",
        ],
        &signals,
    )?;
    poll.watch(guard.bus.as_fd(), BUS)?;
    poll.watch(monitor.out.as_fd(), MONITOR)?;
    poll.watch(journal.out.as_fd(), JOURNAL)?;
    poll.watch(notices.as_fd(), CHECK_NOTICE)?;
    poll.watch(signals.as_fd(), SIGNAL)?;
    poll.watch(signals.termination.as_fd(), STOP)?;
    let mut zerotier = zerotier_files::ZeroTierFiles::new()?;
    poll.watch(zerotier.as_fd(), ZEROTIER)?;
    guard.zerotier_changed(zerotier.bridged());
    poll.watch(guard.names.as_fd(), NAMES)?;
    poll.watch(guard.trusting.probes().as_fd(), PROBES)?;
    poll.watch(guard.retry.as_fd(), RETRY)?;
    poll.watch(guard.trusting.pause.as_fd(), PROBE_RETRY)?;
    guard.refresh()?;
    tools::ready();
    loop {
        match poll.wait()? {
            BUS => guard.bus_ready()?,
            MONITOR => {
                let batch = monitor.read()?;
                if batch.closed {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }

                guard.links_changed(&batch.lines);
            }
            JOURNAL => {
                let batch = journal.read()?;
                // Close access before accounting for the final records on EOF.
                if batch.closed {
                    apply(backend, &firewall::close_allows(backend))?;
                }

                for line in batch.lines {
                    match refusal::record(&line) {
                        Some(refusal) if !batch.closed => guard.refused(&refusal)?,
                        Some(_) => {}
                        None => guard.journal(&line),
                    }
                }

                if batch.closed {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
            CHECK_NOTICE => {
                check_notice::receive(&notices, |account, source, notify| {
                    guard.new_device(account, source, notify);
                })?;
            }
            SIGNAL => {
                if signals.read()?.0 == SIGUSR1 {
                    guard.reload();
                }
            }
            ZEROTIER => {
                if zerotier.changed()? {
                    guard.zerotier_changed(zerotier.bridged());
                }
            }
            NAMES => guard.names_ready()?,
            PROBES => guard.probes_ready()?,
            RETRY => guard.retry_due()?,
            PROBE_RETRY => guard.probes_retry_due()?,
            STOP => return Ok(()),
            _ => {}
        }
        guard.settle()?;
    }
}

#[cfg(test)]
mod tests {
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
