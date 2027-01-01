//! Reveal only the new scene. A lock transition never owns a client image,
//! and has no say in surface visibility, authentication or input dispatch.

use crate::render::animation::login::AnimationLoginState as _;
use crate::render::animation::login::report::LoginReportState as _;
use crate::window_management::layers::LayersSurface as _;
mod presentation;

use super::{Animations, Clock, Motion, Settings};
use crate::state::State;
use crate::trace::Event;
use presentation::Start;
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
    start: Start,
}

/// Opacity fade of one panel layer surface across login or unlock.
pub(super) struct PanelFade {
    id: u32,
    clock: Clock,
    start: Start,
}

impl Reveal {
    fn new(target: Target, rect: Rect, clock: Clock, from: Rgba) -> Self {
        Self {
            target,
            rect,
            clock,
            from,
            alpha: from.alpha,
            start: Start::Running,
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

/// Animation session behaviour of the compositor.
pub(crate) trait AnimationSessionState {
    /// The greeter is a separate compositor. Never fade its sign-in UI.
    /// Outputs still showing the greeter's own picture skip the black fade.
    fn reveal_login(&mut self);
    /// Fade a panel surface in smoothly when it first maps on an output.
    fn fade_panel_on_map(&mut self, id: u32);
    /// Called only on an authorized unlock. Keep custom wallpaper scrims
    /// and include any remaining blank fill on a quick reversal.
    fn reveal_desktop(&mut self);
    fn start_panel_fade(&mut self, ids: &[u32], motion: (Motion, Motion), ms: u64);
    fn reveal_outputs(
        &mut self,
        color: Rgba,
        motion: (Motion, Motion),
        ms: u64,
        skip: &HashSet<u32>,
    );
    fn advance_session(&mut self, now: u64);
    fn advance_panel_fades(&mut self, now: u64);
}

impl AnimationSessionState for State {
    fn reveal_login(&mut self) {
        if !self.session.greeter && !self.session.lock.locked() {
            self.login_revealed(stilra_sys::time::monotonic_ns());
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

    fn fade_panel_on_map(&mut self, id: u32) {
        self.login_layer_mapped(id, stilra_sys::time::monotonic_ns());
        if self.session.greeter || self.session.lock.locked() {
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

    fn reveal_desktop(&mut self) {
        let mut from = self.style.theme.lock_scrim;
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
        if ids.is_empty() || self.session.greeter || self.session.lock.locked() {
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

        let start = Start::for_output(self.clock.presentation || self.clock.fake_kms);
        for &id in ids {
            self.render.anim.panel_fades.retain(|fade| fade.id != id);
            self.render
                .anim
                .panel_fades
                .push(PanelFade { id, clock, start });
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
                run.start = Start::for_output(self.clock.presentation || self.clock.fake_kms);
                anim.session.push(run);
                self.dirty.add(rect);
            }
        }
    }

    fn advance_session(&mut self, now: u64) {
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
            if visible && run.start.waiting() {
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

            if fade.start.waiting() {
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
            if opacity > 0 && surface.visual.is_some_and(|v| v.opacity == 0) {
                self.trace.push(Event::Animation("panel-fade", id, true));
            }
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
                self.trace.push(Event::Animation("panel-fade", id, false));
                self.render.anim.panel_fades.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
