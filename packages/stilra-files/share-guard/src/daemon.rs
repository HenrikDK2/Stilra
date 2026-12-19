//! The root service. It sleeps in epoll on the system bus (NetworkManager),
//! `ip monitor` (links, addresses, neighbours), the journal (Samba's sign-in
//! audit and the connection check), ZeroTier's saved network configurations,
//! signals and the answers of name lookups and router proofs. No timers:
//! idle means no wakeups.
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
use stilra_share_guard::firewall::{self, Backend};
use stilra_sys::event::{Poll, Signals};

use super::tools;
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
const SIGUSR1: u32 = 10;

/// Empty every set; nothing shared means nothing allowed.
pub fn close(backend: Backend) -> io::Result<()> {
    let _ = std::fs::remove_file(stilra_share_guard::runtime::ALLOWED);
    let _ = std::fs::write(stilra_share_guard::runtime::WSDD, "");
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
    pending: Vec<u8>,
}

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
            pending: Vec::new(),
        })
    }

    /// Complete lines read so far. End of file is an error: the guard
    /// exits and systemd's stop command closes the firewall.
    fn read(&mut self) -> io::Result<Vec<Vec<u8>>> {
        let mut buffer = [0; 16 * 1024];
        loop {
            match self.out.read(&mut buffer) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.pending.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        let mut lines = Vec::new();
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            lines.push(line);
        }
        if self.pending.len() > 1 << 20 {
            self.pending.clear();
        }
        Ok(lines)
    }
}

pub fn run(backend: Backend) -> io::Result<()> {
    let mut signals = Signals::new()?;
    let poll = Poll::new()?;
    let mut guard = Guard::start(backend)?;
    let mut monitor = Lines::spawn(
        option_env!("STILRA_IP"),
        &["-o", "monitor", "link", "address", "neigh"],
        &signals,
    )?;
    let mut journal = Lines::spawn(
        option_env!("STILRA_JOURNALCTL"),
        &[
            "--follow",
            "--output=json",
            "--lines=0",
            "--no-pager",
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
                let lines = monitor.read()?;
                guard.links_changed(&lines);
            }
            JOURNAL => {
                for line in journal.read()? {
                    match stilra_share_guard::refusal::record(&line) {
                        Some(refusal) => guard.refused(&refusal)?,
                        None => guard.journal(&line),
                    }
                }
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
