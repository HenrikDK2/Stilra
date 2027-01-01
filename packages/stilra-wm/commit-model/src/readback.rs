//! Wakes of the dma-buf readbacks: one epoll token and one host-fence retry timer.

use std::io;
use stilra_sys::event::{Poll, Timer};

/// Epoll token of fence and readback wakes.
pub const TOKEN: u64 = u64::MAX - 1;

/// One coalesced one-shot timer for all copies between sync and host readiness.
#[derive(Default)]
pub struct Retry {
    timer: Option<Timer>,
    at: Option<u64>,
}

impl Retry {
    pub fn arm(&mut self, poll: &Poll, at: u64) -> io::Result<()> {
        if self.at.is_some_and(|earlier| earlier <= at) {
            return Ok(());
        }

        let timer = match &self.timer {
            Some(timer) => timer,
            None => self.timer.insert(Timer::registered(poll, TOKEN)?),
        };
        timer.set_at(at)?;
        self.at = Some(at);
        Ok(())
    }

    pub fn drain(&mut self) {
        let Some(timer) = &self.timer else { return };
        match timer.expired() {
            Ok(true) => self.at = None,
            Ok(false) => {}
            Err(error) => {
                stilra_log::warn!("dmabuf", "read host retry timer: {error}");
                self.timer = None;
                self.at = None;
            }
        }
    }
}
