//! The short-lived banner that tells the user about a problem. It sits below launching and
//! configuration, which both raise it.

use crate::state::State;
use std::io;

impl State {
    pub fn show_notice(&mut self, message: &str) {
        stilra_log::warn!("config", "{message}");
        self.show_banner(message);
    }

    pub(crate) fn show_banner(&mut self, message: &str) {
        if let Err(e) = self
            .overlays
            .notice
            .timer
            .set(self.overlays.notice.duration_ns.max(1))
        {
            stilra_log::warn!("config", "shortcut notice timer: {e}");
            return;
        }

        let banner = crate::overlay::Banner::message(self.w, self.h, message, &self.style.theme);
        self.dirty.add(banner.rect);
        let old = self.overlays.banner.replace(banner);

        if let Some(b) = &old {
            self.dirty.add(b.rect);
        }

        self.overlays.notice.previous.get_or_insert(old);
    }

    pub fn expire_notice(&mut self) -> io::Result<()> {
        if !self.overlays.notice.timer.expired()? {
            return Ok(());
        }

        if let Some(previous) = self.overlays.notice.previous.take() {
            if let Some(b) = self.overlays.banner.take() {
                self.dirty.add(b.rect);
            }

            if let Some(b) = &previous {
                self.dirty.add(b.rect);
            }

            self.overlays.banner = previous;
            stilra_log::info!("config", "shortcut notice expired");
        }

        Ok(())
    }
}
