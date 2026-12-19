//! Deferred release of resident client SHM pages once a capture session idles.

use super::Lender;
use crate::capture::{
    IDLE_PAGES, Session,
    jobs::{Jobs, Owner},
    session::{Residency, SLOTS},
};
use crate::state::State;
use std::io::{self, ErrorKind};
use stilra_sys::{
    event::{Poll, Timer},
    time::monotonic_ns,
};

/// A pending request can precede the next client commit by a frame interval.
const KEEP_PAGES_NS: u64 = 100_000_000;

#[derive(Default)]
pub(in crate::capture) struct IdlePages {
    timer: Option<Timer>,
    armed: Option<u64>,
}

impl IdlePages {
    fn arm(&mut self, poll: &Poll, deadline: u64) -> io::Result<()> {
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

    fn expire(&mut self) -> io::Result<bool> {
        let Some(timer) = &mut self.timer else {
            return Ok(false);
        };

        match timer.consume() {
            Ok(()) => self.armed = None,
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
            Err(error) => return Err(error),
        }

        Ok(true)
    }
}

impl State {
    pub(crate) fn capture_idle_pages_ready(&mut self) -> io::Result<()> {
        let capture = &mut self.capture;

        if !capture.idle_pages.expire()? {
            return Ok(());
        }

        let now = monotonic_ns();
        let mut next = None;

        for session in &mut capture.sessions {
            if let Some(deadline) = session.release_at {
                if deadline <= now {
                    release_idle_pages(session, &mut capture.jobs, &self.dma_poll);
                } else {
                    next = Some(next.map_or(deadline, |at: u64| at.min(deadline)));
                }
            }
        }

        if let Some(deadline) = next
            && capture.idle_pages.arm(&self.dma_poll, deadline).is_err()
        {
            for session in &mut capture.sessions {
                if session.release_at.is_some() {
                    release_idle_pages(session, &mut capture.jobs, &self.dma_poll);
                }
            }
        }

        Ok(())
    }
}

/// Debounce an empty capture request until the session actually settles.
pub(in crate::capture) fn defer_page_release(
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
pub(in crate::capture) fn release_idle_pages(session: &mut Session, jobs: &mut Jobs, poll: &Poll) {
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
