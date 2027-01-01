//! Running the expired idle-page timers of the capture sessions.

use super::release_idle_pages;
use crate::state::State;
use std::io;
use stilra_sys::time::monotonic_ns;

pub(crate) trait IdlePagesReady {
    fn capture_idle_pages_ready(&mut self) -> io::Result<()>;
}

impl IdlePagesReady for State {
    fn capture_idle_pages_ready(&mut self) -> io::Result<()> {
        let capture = &mut self.capture;

        if !capture.idle_pages.expire()? {
            return Ok(());
        }

        let now = monotonic_ns();
        let mut next = None;

        for session in &mut capture.sessions {
            if let Some(deadline) = session.release_at {
                if deadline <= now {
                    release_idle_pages(session, &mut capture.jobs, &self.sync.poll);
                } else {
                    next = Some(next.map_or(deadline, |at: u64| at.min(deadline)));
                }
            }
        }

        if let Some(deadline) = next
            && capture.idle_pages.arm(&self.sync.poll, deadline).is_err()
        {
            for session in &mut capture.sessions {
                if session.release_at.is_some() {
                    release_idle_pages(session, &mut capture.jobs, &self.sync.poll);
                }
            }
        }

        Ok(())
    }
}
