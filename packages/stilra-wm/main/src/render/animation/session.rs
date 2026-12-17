//! Reveal only the new scene. A lock transition never owns a client image,
//! and has no say in surface visibility, authentication or input dispatch.

use super::{Animations, Clock, Motion, Settings};
use crate::state::State;
use std::collections::HashSet;
use std::time::Duration;
use stilra_color::Rgba;
use wm_core::layout::Rect;

enum Target {
    LockSurface(u32),
    DesktopOutput(u32),
}

/// An output's blank fill on entry or its readability scrim on return.
pub(super) struct Reveal {
    target: Target,
    rect: Rect,
    clock: Clock,
    from: Rgba,
    alpha: u8,
    /// A frame with this sequence was queued before the reveal.
    pending: Option<u64>,
}

impl Reveal {
    fn new(target: Target, rect: Rect, clock: Clock, from: Rgba) -> Self {
        Self {
            target,
            rect,
            clock,
            from,
            alpha: from.alpha,
            pending: None,
        }
    }
}

impl Animations {
    pub(crate) fn session_shades(&self, damage: Rect) -> impl Iterator<Item = (Rect, Rgba)> {
        self.session.iter().map(move |run| {
            let color = Rgba {
                alpha: run.alpha,
                ..run.from
            };
            (run.rect.clip(damage), color)
        })
    }

    /// Only start the clock on the first flip containing the new scene.
    /// Input events and an in-flight lock buffer must not consume the fade.
    pub(crate) fn session_presented(&mut self, sequence: u64) {
        for run in &mut self.session {
            if run.pending.is_some_and(|previous| previous != sequence) {
                run.pending = None;
                // The flip may have waited in the event queue during startup.
                run.clock.start = stilra_sys::time::monotonic_ns();
            }
        }
    }

    /// The client may take time to prepare a wallpaper. Start only once the
    /// lock's first buffer actually maps, independently on each output.
    pub(crate) fn reveal_lock(
        &mut self,
        surface: &crate::state::Surface,
        output: Option<Rect>,
        theme: &stilra_color::Theme,
    ) {
        let Some(rect) = output.filter(|_| surface.rect.is_none()) else {
            return;
        };

        // Remaps before the next frame replace, never stack, the previous fill.
        self.session.retain(|entry| entry.rect != rect);
        if let Some(clock) = self.clock(self.settings.open, stilra_sys::time::monotonic_ns()) {
            let [_, red, green, blue] = theme.desktop_background.premultiplied_argb().to_be_bytes();
            let from = Rgba::opaque(red, green, blue);
            self.session.push(Reveal::new(
                Target::LockSurface(surface.id),
                rect,
                clock,
                from,
            ));
        }
    }
}

impl State {
    /// The greeter is a separate compositor. Never fade its sign-in UI.
    /// Outputs still showing the greeter's own picture skip the black fade.
    pub(crate) fn reveal_login(&mut self) {
        if !self.greeter && !self.session_lock.locked() {
            let content = self.login_content();
            self.reveal_outputs(
                Rgba::opaque(0, 0, 0),
                (self.render.anim.settings.open, Settings::default().open),
                300,
                &content,
            );
        }
    }

    /// Called only on an authorized unlock. Keep custom wallpaper scrims
    /// and include any remaining blank fill on a quick reversal.
    pub(crate) fn reveal_desktop(&mut self) {
        let mut from = self.theme.lock_scrim;
        if from == stilra_color::Theme::default().lock_scrim {
            from.alpha = 184;
        }
        self.reveal_outputs(
            from,
            (self.render.anim.settings.close, Settings::default().close),
            260,
            &HashSet::new(),
        );
    }

    // The configuration stores resolved values. Stock open/close durations
    // select the session defaults, while other durations (including off) win.
    fn reveal_outputs(
        &mut self,
        color: Rgba,
        (mut motion, default): (Motion, Motion),
        ms: u64,
        skip: &HashSet<u32>,
    ) {
        if motion.duration == default.duration {
            motion.duration = Duration::from_millis(ms);
        }
        let anim = &mut self.render.anim;
        let entries = std::mem::take(&mut anim.session);
        let Some(clock) = anim.clock(motion, stilra_sys::time::monotonic_ns()) else {
            return;
        };

        for output in self.outputs.iter().filter(|o| !skip.contains(&o.id)) {
            let rect = output.canvas;
            let mut from = color;
            if let Some(entry) = entries.iter().find(|entry| entry.rect == rect) {
                from = from.lerp(entry.from, f32::from(entry.alpha) / 255.);
            }

            if from.alpha != 0 {
                let mut run = Reveal::new(Target::DesktopOutput(output.id), rect, clock, from);
                run.pending = (self.presentation_clock || self.fake_kms_clock).then_some(self.seq);
                anim.session.push(run);
                self.dirty.add(rect);
            }
        }
    }

    pub(super) fn advance_session(&mut self, now: u64) {
        self.render.anim.session.retain_mut(|run| {
            let visible = match run.target {
                Target::LockSurface(id) => self
                    .surfaces
                    .iter()
                    .any(|s| s.id == id && s.rect == Some(run.rect)),
                Target::DesktopOutput(id) => self
                    .outputs
                    .iter()
                    .any(|o| o.id == id && o.canvas == run.rect),
            };
            if visible && run.pending.is_some() {
                return true;
            }
            let (t, done) = run.clock.progress(now);
            let alpha = (f32::from(run.from.alpha) * (1. - t)).round() as u8;
            if !visible || run.alpha != alpha {
                self.dirty.add(run.rect);
            }

            run.alpha = alpha;
            visible && !done && alpha != 0
        });
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    fn state() -> State {
        let (harness, _client) = crate::testing::PassHarness::new(false);
        let (_display, mut state) = harness.into_parts();
        state.render.anim.settings = Settings::default();
        state.presentation_clock = true;
        state
    }

    #[stilra_unit::test]
    fn login_waits_for_first_new_flip_even_after_a_startup_stall() {
        let mut state = state();
        state.greeter = true;
        state.reveal_login();
        assert!(!state.render.anim.scene_overlay());
        state.greeter = false;
        state.seq = 5;
        state.reveal_login();
        state.render.anim.session_presented(5);
        state.advance_session(stilra_sys::time::monotonic_ns() + 2_000_000_000);
        let canvas = state.outputs[0].canvas;
        assert_eq!(
            state.render.anim.session_shades(canvas).next(),
            Some((canvas, Rgba::opaque(0, 0, 0)))
        );
        assert!(state.pending_callbacks());
        state.render.anim.session_presented(6);
        let start = state.render.anim.session[0].clock.start;
        state.advance_session(start + 150_000_000);
        let run = &state.render.anim.session[0];
        assert_eq!(run.clock.duration, 300_000_000);
        assert!(run.alpha > 0 && run.alpha < 255);
        state.render.anim.session_presented(7);
        state.advance_session(start + 300_000_000);
        assert!(!state.render.anim.scene_overlay());
    }

    #[stilra_unit::test]
    fn unlock_respects_scrim_speed_and_relock() {
        let mut state = state();
        state.presentation_clock = false;
        state.fake_kms_clock = true;
        state.render.anim.settings.speed = 2.;
        state.reveal_desktop();
        let run = &state.render.anim.session[0];
        assert_eq!(run.alpha, 184);
        assert_eq!(run.clock.duration, 130_000_000);
        assert_eq!(run.pending, Some(state.seq));
        state.cancel_animations_for_lock();
        assert!(!state.render.anim.active());
        state.theme.lock_scrim = Rgba::from_u32(0x00000000);
        state.reveal_desktop();
        assert!(!state.render.anim.active());
        state.theme.lock_scrim = Rgba::from_u32(0x234567ab);
        state.render.anim.settings.close.duration = Duration::from_millis(80);
        state.reveal_desktop();
        let run = &state.render.anim.session[0];
        assert_eq!(run.from, state.theme.lock_scrim);
        assert_eq!(run.clock.duration, 40_000_000);
        state.outputs.clear();
        state.advance_session(0);
        assert!(!state.render.anim.active());
    }

    #[stilra_unit::test]
    fn reduced_motion_never_queues_a_shade() {
        let mut state = state();
        state.render.anim.settings.enabled = false;
        state.reveal_login();
        assert!(!state.render.anim.active());
        state.reveal_desktop();
        assert!(!state.render.anim.active());
        let settings = &mut state.render.anim.settings;
        settings.enabled = true;
        settings.open.duration = Duration::ZERO;
        settings.close.duration = Duration::ZERO;
        state.reveal_login();
        assert!(!state.render.anim.active());
        state.reveal_desktop();
        assert!(!state.render.anim.active());
    }
}
