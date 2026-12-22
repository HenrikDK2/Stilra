//! Greeter outcomes that end or interrupt a sign-in: leaving, failure and power actions.

use super::{App, Stage};
use stilra_login::{PowerAction, RequestKind};

impl App {
    /// Fade the sign-in and the blur out, then let `frame` paint the sharp backdrop and exit;
    /// straight to that final frame under reduced motion.
    pub(super) fn leave(&mut self) {
        self.note.clear();
        self.failed = false;
        self.feel.leave(stilra_wlclient::monotonic_ns());
        self.stage = Stage::Leaving;
        self.screens.invalidate();
    }

    pub(super) fn failure(&mut self, error: String) {
        self.choose();
        self.feel.start_shake(stilra_wlclient::monotonic_ns());
        self.note = error;
        self.failed = true;
    }

    pub(super) fn power(&mut self, action: PowerAction) {
        self.stage = Stage::Busy;
        self.note = "Requesting power action…".into();
        self.failed = false;
        self.screens.invalidate_content();
        let mail = self.power.clone();

        RequestKind::Power {
            action,
            interactive: false,
        }
        .spawn(move |result| {
            let _ = mail.send(result);
        });
    }
}
