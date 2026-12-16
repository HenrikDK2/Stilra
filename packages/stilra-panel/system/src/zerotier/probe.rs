//! Is the device answering? One TCP connect to SMB (445) per device.
//!
//! A completed connect proves the file-sharing port is open; a refusal proves
//! the host is up with nothing listening; silence proves nothing, because
//! Windows and macOS firewalls drop rather than refuse. ICMP would be lighter,
//! but unprivileged echo needs `net.ipv4.ping_group_range`, which excludes
//! ordinary users on this system, and Windows drops echo by default. The
//! connect needs no privilege, spawns no process and, unlike a ping, tests the
//! port the Files app actually uses.
use std::{
    io::ErrorKind,
    net::{SocketAddr, TcpStream},
    thread,
    time::Duration,
};

use super::clock::Moment;

pub(super) const SMB_PORT: u16 = 445;
/// A silent host costs one timeout per batch, so keep both bounded.
const BATCH: usize = 32;
pub(super) const MAX_TARGETS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Smb {
    /// The connection completed: file sharing is reachable.
    Open,
    /// Refused: the device is up but is not sharing.
    Closed,
    /// No answer within the timeout: unknown, not offline.
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub smb: Smb,
    pub rtt_ms: Option<u32>,
}

/// Round to 5 ms, so connect-time jitter does not republish an unchanged list.
fn quantize(ms: u32) -> u32 {
    (ms + 2) / 5 * 5
}

fn connect(target: SocketAddr, timeout: Duration) -> Reach {
    let started = Moment::now();
    let rtt = |started: Moment| Some(quantize(started.elapsed().as_millis().min(60_000) as u32));
    match TcpStream::connect_timeout(&target, timeout) {
        Ok(_) => Reach {
            smb: Smb::Open,
            rtt_ms: rtt(started),
        },
        Err(error) if error.kind() == ErrorKind::ConnectionRefused => Reach {
            smb: Smb::Closed,
            rtt_ms: rtt(started),
        },
        Err(_) => Reach {
            smb: Smb::Silent,
            rtt_ms: None,
        },
    }
}

/// Probe each target concurrently, in batches. Extra targets beyond the cap
/// are reported silent rather than queried.
pub(super) fn probe(targets: &[SocketAddr], timeout: Duration) -> Vec<Reach> {
    let silent = Reach {
        smb: Smb::Silent,
        rtt_ms: None,
    };
    let mut out = Vec::with_capacity(targets.len());
    let (probed, skipped) = targets.split_at(targets.len().min(MAX_TARGETS));
    for batch in probed.chunks(BATCH) {
        thread::scope(|scope| {
            #[expect(
                clippy::needless_collect,
                reason = "perf-ok: every thread starts before the first join"
            )]
            let jobs: Vec<_> = batch
                .iter()
                .map(|target| scope.spawn(move || connect(*target, timeout)))
                .collect();
            out.extend(jobs.into_iter().map(|job| job.join().unwrap_or(silent)));
        });
    }
    out.extend(skipped.iter().map(|_| silent));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, TcpListener};

    const WAIT: Duration = Duration::from_millis(500);

    fn local(port: u16) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, port))
    }

    #[test]
    fn open_closed_and_silent_are_told_apart() {
        let open = TcpListener::bind(local(0)).unwrap();
        let closed = TcpListener::bind(local(0)).unwrap();
        let closed_port = closed.local_addr().unwrap().port();
        drop(closed);
        // TEST-NET-1: never routed, so the connect fails or times out.
        let nowhere = SocketAddr::from((Ipv4Addr::new(192, 0, 2, 1), SMB_PORT));
        let found = probe(
            &[
                local(open.local_addr().unwrap().port()),
                local(closed_port),
                nowhere,
            ],
            WAIT,
        );
        assert_eq!(found[0].smb, Smb::Open);
        assert_eq!(found[1].smb, Smb::Closed);
        assert!(found[0].rtt_ms.is_some() && found[1].rtt_ms.is_some());
        if found[2].smb != Smb::Silent {
            // An egress proxy or firewall that answers for every address (this repository's
            // cloud container refuses) cannot show the drop the test needs.
            eprintln!(
                "skipped: this network answers for TEST-NET-1: {:?}",
                found[2]
            );
            return;
        }
        assert_eq!(found[2].rtt_ms, None);
    }

    #[test]
    fn round_trip_times_are_reported_in_five_millisecond_steps() {
        let steps: Vec<_> = (0..14).map(quantize).collect();
        assert_eq!(steps, [0, 0, 0, 5, 5, 5, 5, 5, 10, 10, 10, 10, 10, 15]);
    }

    #[test]
    fn results_keep_target_order_and_the_cap_reports_the_rest_silent() {
        let listener = TcpListener::bind(local(0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let targets = vec![local(port); MAX_TARGETS + 5];
        let found = probe(&targets, WAIT);
        assert_eq!(found.len(), targets.len());
        assert!(
            found[..MAX_TARGETS]
                .iter()
                .all(|reach| reach.smb == Smb::Open)
        );
        assert!(
            found[MAX_TARGETS..]
                .iter()
                .all(|reach| reach.smb == Smb::Silent)
        );
        assert!(probe(&[], WAIT).is_empty());
    }
}
