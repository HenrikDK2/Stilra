//! Readiness-driven logind suspend request.

use crate::State;
use stilra_login::{PowerAction, RequestKind};

pub(crate) const SUSPEND_TOKEN: u64 = 1 << 57;

impl State {
    pub(super) fn request_suspend(&mut self) {
        if self.idle.suspend.enabled
            && self.idle.suspend.request.is_none()
            && self.programs.lock_watcher_running()
        {
            let request = RequestKind::Power {
                action: PowerAction::Suspend,
                interactive: false,
            };

            match request.connect(&self.dma_poll, SUSPEND_TOKEN) {
                Ok(suspend) => self.idle.suspend.request = Some(suspend),
                Err(error) => stilra_log::warn!("app", "idle suspend: {error}"),
            }
        }
    }

    pub(crate) fn suspend_ready(&mut self) {
        let Some(mut suspend) = self.idle.suspend.request.take() else {
            return;
        };

        match suspend.ready(&self.dma_poll) {
            Ok(false) => self.idle.suspend.request = Some(suspend),
            Ok(true) => {}
            Err(error) => stilra_log::warn!("app", "idle suspend: {error}"),
        }
    }
}
