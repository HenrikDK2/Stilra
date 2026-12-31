//! Portal glue for [`Screenshots`]: calls, picker answers, wm capture events
//! and finished saves.
use super::Portal;
use crate::picker::PickOutcome;
use crate::screenshot::{Env, Screenshots};
use wm_portal_core::capture::{CaptureEvent, Key};

use std::io;
use stilra_dbus::Message;

impl Portal {
    /// Runs `step` on the screenshot jobs with the services they need.
    fn with_screenshots<R>(&mut self, step: impl FnOnce(&mut Screenshots, &mut Env) -> R) -> R {
        let mut env = Env {
            bus: &mut self.bus,
            picker: self.picker.as_mut(),
            requests: &mut self.wm_requests,
            wm: self.wm.is_some(),
        };

        step(&mut self.screenshots, &mut env)
    }

    pub(super) fn screenshot_call(&mut self, call: &Message) -> io::Result<()> {
        self.with_screenshots(|screenshots, env| screenshots.call(call, env))
    }

    pub(super) fn screenshots_close_all(&mut self) -> io::Result<()> {
        self.with_screenshots(|screenshots, env| screenshots.close_all(env))
    }

    pub(super) fn screenshot_pick(&mut self, ticket: u64, outcome: PickOutcome) -> io::Result<()> {
        self.with_screenshots(|screenshots, env| screenshots.pick_outcome(ticket, outcome, env))
    }

    /// Color overlays that came up: capture the output each one covers.
    pub(super) fn screenshot_views(&mut self, views: Vec<(u64, String)>) -> io::Result<()> {
        self.with_screenshots(|screenshots, env| screenshots.views(views, env))
    }

    pub(super) fn screenshot_capture(&mut self, key: Key, event: CaptureEvent) -> io::Result<()> {
        self.with_screenshots(|screenshots, env| screenshots.capture_event(key, event, env))
    }

    /// A worker thread finished writing a screenshot.
    pub(super) fn screenshots_saved(&mut self) -> io::Result<()> {
        self.with_screenshots(|screenshots, env| screenshots.saved(env))
    }
}
