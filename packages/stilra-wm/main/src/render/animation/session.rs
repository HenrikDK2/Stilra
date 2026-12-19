//! Reveal only the new scene. A lock transition never owns a client image,
//! and has no say in surface visibility, authentication or input dispatch.

use super::{Animations, Clock, Motion, Settings};
use crate::state::State;
use std::collections::HashSet;
use std::time::Duration;
use stilra_color::Rgba;
use wm_core::layout::Rect;

const LOGIN_MS: u64 = 300;
const UNLOCK_MS: u64 = 260;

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

/// Opacity fade of one panel layer surface across login or unlock.
pub(super) struct PanelFade {
    id: u32,
    clock: Clock,
    /// A frame with this sequence was queued before the fade started.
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

// The configuration stores resolved values. Stock open/close durations
// select the session defaults, while other durations (including off) win.
fn session_motion((mut motion, default): (Motion, Motion), ms: u64) -> Motion {
    if motion.duration == default.duration {
        motion.duration = Duration::from_millis(ms);
    }
    motion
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
        let mut started = None;
        for run in &mut self.session {
            if run.pending.is_some_and(|previous| previous != sequence) {
                run.pending = None;
                // The flip may have waited in the event queue during startup.
                run.clock.start = *started.get_or_insert_with(stilra_sys::time::monotonic_ns);
            }
        }
        for fade in &mut self.panel_fades {
            if fade.pending.is_some_and(|previous| previous != sequence) {
                fade.pending = None;
                fade.clock.start = *started.get_or_insert_with(stilra_sys::time::monotonic_ns);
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
            let motion = (self.render.anim.settings.open, Settings::default().open);
            self.reveal_outputs(Rgba::opaque(0, 0, 0), motion, LOGIN_MS, &content);
            let panels: Vec<u32> = self
                .surfaces
                .iter()
                .filter(|s| s.is_panel() && s.mapped && s.rect.is_some())
                .map(|s| s.id)
                .collect();
            self.start_panel_fade(&panels, motion, LOGIN_MS);
        }
    }

    /// Fade a panel surface in smoothly when it first maps on an output.
    pub(crate) fn fade_panel_on_map(&mut self, id: u32) {
        if self.greeter || self.session_lock.locked() {
            return;
        }
        let visible_panel = self
            .surfaces
            .iter()
            .any(|s| s.id == id && s.is_panel() && s.mapped && s.rect.is_some());
        if !visible_panel {
            return;
        }
        let motion = (self.render.anim.settings.open, Settings::default().open);
        self.start_panel_fade(&[id], motion, LOGIN_MS);
    }

    /// Called only on an authorized unlock. Keep custom wallpaper scrims
    /// and include any remaining blank fill on a quick reversal.
    pub(crate) fn reveal_desktop(&mut self) {
        let mut from = self.theme.lock_scrim;
        if from == stilra_color::Theme::default().lock_scrim {
            from.alpha = 184;
        }
        let motion = (self.render.anim.settings.close, Settings::default().close);
        self.reveal_outputs(from, motion, UNLOCK_MS, &HashSet::new());
        let panels: Vec<u32> = self
            .surfaces
            .iter()
            .filter(|s| s.is_panel() && s.mapped)
            .map(|s| s.id)
            .collect();
        self.start_panel_fade(&panels, motion, UNLOCK_MS);
    }

    fn start_panel_fade(&mut self, ids: &[u32], motion: (Motion, Motion), ms: u64) {
        if ids.is_empty() || self.greeter || self.session_lock.locked() {
            return;
        }
        let motion = session_motion(motion, ms);
        let now = stilra_sys::time::monotonic_ns();
        let Some(clock) = self.render.anim.clock(motion, now) else {
            for &id in ids {
                self.render.anim.panel_fades.retain(|fade| fade.id != id);
                if let Some(surface) = self.surfaces.iter_mut().find(|s| s.id == id)
                    && let Some(visual) = surface.visual.take()
                {
                    self.dirty.add(visual.visible());
                }
            }
            return;
        };

        let pending = (self.presentation_clock || self.fake_kms_clock).then_some(self.seq);
        for &id in ids {
            self.render.anim.panel_fades.retain(|fade| fade.id != id);
            self.render
                .anim
                .panel_fades
                .push(PanelFade { id, clock, pending });
            if let Some(surface) = self.surfaces.iter_mut().find(|s| s.id == id)
                && let Some(rect) = surface.rect
            {
                surface.visual = Some(super::Visual {
                    tile: rect,
                    clip: None,
                    base: rect,
                    opacity: 0,
                    stretch: false,
                });
                self.dirty.add(rect);
            }
        }
    }

    fn reveal_outputs(
        &mut self,
        color: Rgba,
        motion: (Motion, Motion),
        ms: u64,
        skip: &HashSet<u32>,
    ) {
        let motion = session_motion(motion, ms);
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

        self.advance_panel_fades(now);
    }

    fn advance_panel_fades(&mut self, now: u64) {
        let mut i = 0;
        let mut ids = crate::state::IdLookups::default();

        while i < self.render.anim.panel_fades.len() {
            let fade = &self.render.anim.panel_fades[i];
            let id = fade.id;

            let Some(at) = ids.find(&self.surfaces, id) else {
                self.render.anim.panel_fades.swap_remove(i);
                continue;
            };
            let surface = &mut self.surfaces[at];
            let Some(rect) = surface.rect else {
                if let Some(visual) = surface.visual.take() {
                    self.dirty.add(visual.visible());
                }
                self.render.anim.panel_fades.swap_remove(i);
                continue;
            };

            if fade.pending.is_some() {
                let visual = Some(super::Visual {
                    tile: rect,
                    clip: None,
                    base: rect,
                    opacity: 0,
                    stretch: false,
                });
                if surface.visual != visual {
                    surface.visual = visual;
                    self.dirty.add(rect);
                }
                i += 1;
                continue;
            }

            let (t, done) = fade.clock.progress(now);
            let opacity = (t.clamp(0.0, 1.0) * 100.0).round() as u8;
            let finished = done || opacity >= 100;
            let visual = if finished {
                None
            } else {
                Some(super::Visual {
                    tile: rect,
                    clip: None,
                    base: rect,
                    opacity,
                    stretch: false,
                })
            };

            if surface.visual != visual {
                if let Some(old) = surface.visual {
                    self.dirty.add(old.visible());
                }
                surface.visual = visual;
                self.dirty.add(rect);
            }

            if finished {
                self.render.anim.panel_fades.swap_remove(i);
            } else {
                i += 1;
            }
        }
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

    fn panel_state() -> (crate::testing::scene::Scene, u32, Rect) {
        use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::{
            Anchor, ZwlrLayerSurfaceV1,
        };
        let mut scene = crate::testing::scene::Scene::new(1);
        let idx = scene.surface(0, 1);
        let wl_surface = scene.state.surfaces[idx].obj.clone();
        let role = scene.clients[0]
            .0
            .create_resource::<ZwlrLayerSurfaceV1, _, State>(&scene.display.handle(), 4, wl_surface)
            .unwrap();
        let output_id = scene.state.outputs[0].id;
        scene.state.render.anim.settings = Settings::default();
        scene.state.presentation_clock = true;
        let surface = &mut scene.state.surfaces[idx];
        surface.layer = Some(role);
        surface.layer_namespace = "panel".into();
        surface.layer_output = output_id;
        surface.layer_layout.stack = 2;
        surface.layer_layout.anchor = Anchor::Top | Anchor::Bottom | Anchor::Left;
        surface.layer_layout.size = (72, 0);
        surface.layer_layout.zone = 72;
        surface.mapped = true;
        let id = surface.id;
        scene.state.arrange();
        let rect = scene
            .state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.rect)
            .expect("arranged panel rect");
        (scene, id, rect)
    }

    #[stilra_unit::test]
    fn panel_login_map_fades_over_handoff_and_stops_at_rest() {
        let (mut scene, id, rect) = panel_state();
        let state = &mut scene.state;
        let output = state.outputs[0].id;
        state.begin_login(&[output]);
        state.seq = 3;
        state.reveal_login();
        assert!(
            !state.render.anim.scene_overlay(),
            "handoff skips black shade"
        );
        assert!(state.render.anim.active());
        assert!(state.render.anim.moving());
        assert_eq!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .map(|v| v.opacity),
            Some(0)
        );

        // Stale flip does not start the clock.
        state.render.anim.session_presented(3);
        state.advance_session(stilra_sys::time::monotonic_ns() + 2_000_000_000);
        assert_eq!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .map(|v| v.opacity),
            Some(0)
        );
        assert!(state.pending_callbacks());

        // First new flip starts the 300 ms login fade.
        state.render.anim.session_presented(4);
        let start = state.render.anim.panel_fades[0].clock.start;
        assert_eq!(state.render.anim.panel_fades[0].clock.duration, 300_000_000);
        state.advance_session(start + 100_000_000);
        let mid = state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .expect("mid-fade visual");
        assert_eq!(mid.tile, rect);
        assert!(mid.opacity > 0 && mid.opacity < 100);

        // Completion clears visual and leaves zero active animations.
        state.advance_session(start + 300_000_000);
        assert!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .is_none()
        );
        assert!(!state.render.anim.active());
        assert!(!state.render.anim.moving());
    }

    #[stilra_unit::test]
    fn panel_fade_on_map_respects_lock_and_unlock_transition() {
        let (mut scene, id, rect) = panel_state();
        let state = &mut scene.state;
        state.seq = 10;
        state.fade_panel_on_map(id);
        assert!(state.render.anim.active());

        // Locking cancels any in-progress panel fade and hides the panel.
        state.session_lock.set_locked(true);
        state.cancel_animations_for_lock();
        state.surfaces.iter_mut().find(|s| s.id == id).unwrap().rect = None;
        assert!(!state.render.anim.active());
        assert!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .is_none()
        );

        // Unlocking starts the 260 ms unlock fade (scaled by speed) in sync with reveal_desktop.
        state.render.anim.settings.speed = 2.0;
        state.session_lock.set_locked(false);
        state.reveal_desktop();
        // Arrange restores panel rect right after reveal_desktop().
        state.surfaces.iter_mut().find(|s| s.id == id).unwrap().rect = Some(rect);
        state.advance_session(stilra_sys::time::monotonic_ns());
        assert_eq!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .map(|v| v.opacity),
            Some(0)
        );
        state.render.anim.session_presented(11);
        let start = state.render.anim.panel_fades[0].clock.start;
        assert_eq!(state.render.anim.panel_fades[0].clock.duration, 130_000_000);
        assert_eq!(state.render.anim.session[0].clock.start, start);

        state.advance_session(start + 65_000_000);
        let mid = state
            .surfaces
            .iter()
            .find(|s| s.id == id)
            .unwrap()
            .visual
            .expect("mid-unlock visual");
        assert!(mid.opacity > 0 && mid.opacity < 100);

        state.advance_session(start + 130_000_000);
        assert!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .is_none()
        );
        assert!(!state.render.anim.active());
    }

    #[stilra_unit::test]
    fn panel_fade_respects_reduced_motion_and_hidden_surfaces() {
        let (mut scene, id, _rect) = panel_state();
        let state = &mut scene.state;
        state.render.anim.settings.enabled = false;
        state.fade_panel_on_map(id);
        assert!(!state.render.anim.active());
        assert!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .is_none()
        );

        state.reveal_desktop();
        assert!(!state.render.anim.active());
        assert!(
            state
                .surfaces
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .visual
                .is_none()
        );

        // Hidden panel (e.g. covered by fullscreen) drops its fade immediately on advance.
        state.render.anim.settings.enabled = true;
        state.surfaces.iter_mut().find(|s| s.id == id).unwrap().rect = None;
        state.reveal_desktop();
        state.render.anim.session.clear();
        state.advance_session(stilra_sys::time::monotonic_ns());
        assert!(!state.render.anim.active());
    }
}
