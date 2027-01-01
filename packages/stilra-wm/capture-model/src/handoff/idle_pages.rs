//! Deferred release of resident client SHM pages once a capture session idles. Running the
//! expired timers is `stilra-wm`'s `capture/handoff/idle_pages.rs`.

use super::Lender;
use crate::{
    IDLE_PAGES, Session,
    jobs::{Jobs, Owner},
    session::{Residency, SLOTS},
};
use std::io;
use stilra_sys::{
    event::{Poll, Timer},
    time::monotonic_ns,
};

/// A pending request can precede the next client commit by a frame interval.
const KEEP_PAGES_NS: u64 = 100_000_000;

#[derive(Default)]
pub struct IdlePages {
    timer: Option<Timer>,
    armed: Option<u64>,
}

impl IdlePages {
    pub fn arm(&mut self, poll: &Poll, deadline: u64) -> io::Result<()> {
        if self.armed.is_some_and(|armed| armed <= deadline) {
            return Ok(());
        }

        let timer = match &self.timer {
            Some(timer) => timer,
            None => self.timer.insert(Timer::registered(poll, IDLE_PAGES)?),
        };

        timer.set_at(deadline)?;
        self.armed = Some(deadline);

        Ok(())
    }

    pub fn expire(&mut self) -> io::Result<bool> {
        let Some(timer) = &self.timer else {
            return Ok(false);
        };
        let expired = timer.expired()?;

        if expired {
            self.armed = None;
        }

        Ok(expired)
    }
}
/// Debounce an empty capture request until the session actually settles.
pub fn defer_page_release(
    session: &mut Session,
    lender: Lender<'_>,
    poll: &Poll,
) {
    if session.release_at.is_some() {
        return;
    }

    let mut resident = session
        .slots
        .iter()
        .map(|slot| slot.resident)
        .filter(|resident| *resident != Residency::Empty);

    match (resident.next(), resident.next()) {
        (None, _) => return,
        (Some(Residency::Rectangle(_)), None) => {}
        _ => return release_idle_pages(session, lender.jobs, poll),
    }

    let deadline = monotonic_ns() + KEEP_PAGES_NS;

    if lender.idle_pages.arm(poll, deadline).is_ok() {
        session.release_at = Some(deadline);
    } else {
        release_idle_pages(session, lender.jobs, poll);
    }
}

/// Drop wm's resident pages on the capture worker, once per idle spell.
pub fn release_idle_pages(session: &mut Session, jobs: &mut Jobs, poll: &Poll) {
    session.release_at = None;
    let mut resident = session.slots.iter_mut().filter_map(|slot| {
        (std::mem::take(&mut slot.resident) != Residency::Empty).then(|| slot.target.clone())
    });
    let written: [_; SLOTS] = std::array::from_fn(|_| resident.next());

    if written[0].is_none() {
        return;
    }

    let discard = move || {
        for target in written.iter().flatten() {
            target.discard_pages();
        }

        Ok(())
    };

    // A worker that cannot start leaves the pages resident, nothing else.
    drop(jobs.spawn(poll, Owner::Release, discard));
}
