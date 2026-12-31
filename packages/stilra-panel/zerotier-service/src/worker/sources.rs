//! The event sources the worker can lose: interface events and the system bus.
use std::os::fd::AsFd;

use stilra_sys::event::Poll;
use stilra_sys_net::netlink::RouteMonitor;

use super::{
    super::{
        Snapshot,
        clock::Moment,
        local::Client,
        revive::Revive,
        rtnl,
        session::{Session, Step},
        units::Units,
    },
    LINKS,
};

/// Interface events: refresh on a ZeroTier change. True when the socket failed
/// and was dropped, which may have hidden a change.
pub(super) fn links_ready<C: Client>(
    links: &mut Revive<RouteMonitor>,
    session: &mut Session<C>,
    messages: &mut Vec<u8>,
) -> bool {
    let Some(monitor) = links.get() else {
        return false;
    };
    messages.clear();
    match monitor.drain(messages) {
        Ok(lost) => {
            if lost || zerotier_event(messages) {
                session.event(Moment::now());
            }
            false
        }
        Err(error) => {
            links.failed(Moment::now(), &error);
            session.event(Moment::now());
            true
        }
    }
}

/// The unit's state changed on the system bus. A failed bus is dropped and rebuilt.
pub(super) fn bus_ready<C: Client>(
    units: &mut Revive<Units>,
    session: &mut Session<C>,
    publish: &mut impl FnMut(Snapshot) -> bool,
) -> Step {
    let mut step = Step::Continue;
    match units.get_mut().map(Units::ready) {
        Some(Ok(states)) => {
            for state in states {
                if let Step::Quit = session.unit(&state, Moment::now(), publish) {
                    step = Step::Quit;
                }
            }
        }
        Some(Err(error)) => units.failed(Moment::now(), &error),
        None => {}
    }
    step
}

/// Watch interface events only while the popup is open. Closed, the socket is
/// removed from epoll, so link churn costs no wakeups; it is drained and
/// ignored on the way back in, because opening reads everything afresh. A
/// socket that fails here is dropped for [`Revive`] to rebuild.
pub(super) fn sync_links(
    poll: &Poll,
    links: &mut Revive<RouteMonitor>,
    wanted: bool,
    watching: &mut bool,
    scratch: &mut Vec<u8>,
) {
    let Some(monitor) = links.get() else {
        *watching = false;
        return;
    };
    if wanted == *watching {
        return;
    }
    let result = if wanted {
        scratch.clear();
        let drained = monitor.drain(scratch).map(drop);
        scratch.clear();
        drained.and_then(|()| poll.watch(monitor.as_fd(), LINKS))
    } else {
        poll.unwatch(monitor.as_fd())
    };
    match result {
        Ok(()) => *watching = wanted,
        Err(error) => {
            links.failed(Moment::now(), &error);
            *watching = false;
        }
    }
}

/// Whether any message concerns a ZeroTier interface (`zt…`).
fn zerotier_event(messages: &[u8]) -> bool {
    rtnl::link_events(messages)
        .iter()
        .any(|event| match &event.name {
            Some(name) => name.starts_with("zt"),
            None => zerotier_index(event.index),
        })
}

/// Address messages carry an index only; map it through sysfs.
fn zerotier_index(index: u32) -> bool {
    std::fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("zt"))
        .any(|entry| {
            std::fs::read_to_string(entry.path().join("ifindex"))
                .is_ok_and(|text| text.trim().parse() == Ok(index))
        })
}
