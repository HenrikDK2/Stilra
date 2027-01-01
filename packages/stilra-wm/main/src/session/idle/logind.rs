//! Readiness-driven logind suspend request.

use crate::State;
use stilra_login::{PowerAction, RequestKind};

pub(crate) const SUSPEND_TOKEN: u64 = 1 << 57;

/// Idle logind behaviour of the compositor.
pub(crate) trait IdleLogindState {
    fn request_suspend(&mut self);
    fn suspend_ready(&mut self);
}

impl IdleLogindState for State {
    fn request_suspend(&mut self) {
        if self.session.idle.suspend.enabled
            && self.session.idle.suspend.request.is_none()
            && self.session.programs.lock_watcher_running()
        {
            let request = RequestKind::Power {
                action: PowerAction::Suspend,
                interactive: false,
            };

            match request.connect(&self.sync.poll, SUSPEND_TOKEN) {
                Ok(suspend) => self.session.idle.suspend.request = Some(suspend),
                Err(error) => stilra_log::warn!("app", "idle suspend: {error}"),
            }
        }
    }

    fn suspend_ready(&mut self) {
        let Some(mut suspend) = self.session.idle.suspend.request.take() else {
            return;
        };

        match suspend.ready(&self.sync.poll) {
            Ok(false) => self.session.idle.suspend.request = Some(suspend),
            Ok(true) => {}
            Err(error) => stilra_log::warn!("app", "idle suspend: {error}"),
        }
    }
}
