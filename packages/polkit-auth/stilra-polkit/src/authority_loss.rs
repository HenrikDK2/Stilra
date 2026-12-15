//! Recovery when the polkit authority leaves or restarts.

use super::{Agent, Outcome, RETRY_NS};
use std::io;
use stilra_polkit_agent::registration::Registration;

impl Agent {
    /// Drop every request of the departed authority; its owner no longer awaits replies.
    pub(super) fn lose_authority(&mut self) {
        stilra_log::info!("polkit", "authority left; waiting to register again");
        self.lost = true;
        self.queue.clear();

        if self.retry.set(RETRY_NS).is_err() {
            self.stop = true;
        }

        if let Some(active) = &mut self.active {
            active.finish(Outcome::Cancelled);
        }
    }

    pub(super) fn reregister(&mut self) -> io::Result<()> {
        match Registration::open(&mut self.bus) {
            Ok(Some(mut registration)) => {
                let pending = std::mem::take(&mut registration.pending);
                self.registration = registration;
                self.lost = false;
                stilra_log::info!("polkit", "authentication agent registered again");

                for msg in pending {
                    self.dispatch(msg)?;
                }
            }
            Ok(None) => self.retry.set(RETRY_NS)?,
            Err(error) => {
                stilra_log::warn!("polkit", "registration retry failed: {error}");
                self.retry.set(RETRY_NS)?;
            }
        }

        Ok(())
    }
}
