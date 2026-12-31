//! The root service. It sleeps in epoll on the system bus (NetworkManager),
//! `ip monitor` (links, addresses, neighbours), the journal (Samba's sign-in
//! audit), connection-check notices, ZeroTier's saved network configurations,
//! signals and the answers of name lookups and router proofs. Timers retry
//! failed updates and refresh router proofs when needed.
mod aging;
mod disk;
mod jobs;
mod lines;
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

use std::{io, os::fd::AsFd};
use stilra_share_guard::{
    audit,
    firewall::{self, Backend},
    refusal,
};
use stilra_sys::event::{Poll, Signals};

use super::{check_notice, tools};
use lines::Lines;
#[cfg(test)]
use lines::PendingLines;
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
    if let Err(error) = std::fs::remove_file(stilra_share_guard::runtime::ALLOWED)
        && error.kind() != io::ErrorKind::NotFound
    {
        stilra_log::warn!(
            "daemon",
            error = error,
            "could not remove allowed state on close"
        );
    }
    if !std::fs::read_to_string(stilra_share_guard::runtime::WSDD)
        .unwrap_or_default()
        .is_empty()
        && let Err(error) = std::fs::write(stilra_share_guard::runtime::WSDD, "")
    {
        stilra_log::warn!(
            "daemon",
            error = error,
            "could not clear wsdd interfaces on close"
        );
    }

    // Owners stop seeing networks: nothing is reachable any more.
    if let Err(error) = std::fs::remove_file(stilra_samba_admin::reach::REACH)
        && error.kind() != io::ErrorKind::NotFound
    {
        stilra_log::warn!(
            "daemon",
            error = error,
            "could not remove reach state on close"
        );
    }

    if let Err(error) = stilra_samba_admin::view::publish() {
        stilra_log::warn!(
            "daemon",
            error = error,
            "could not publish owner view on close"
        );
    }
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
