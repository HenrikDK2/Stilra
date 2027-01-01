//! Per-frame step: move every running animation to the frame time and damage
//! only what it changed.

use crate::render::animation::peek::AnimationPeekState as _;
use crate::render::animation::preview::AnimationPreviewState as _;
use crate::render::animation::session::AnimationSessionState as _;
use crate::render::overview::input::OverviewInputState as _;
use crate::render::white_ease::WhiteEaseState as _;
use crate::session::idle::stages::IdleStagesState as _;
use crate::state::{State, Surface};
use crate::trace::Event;
use crate::window_management::window::WindowSurface as _;

use wm_core::layout::Rect;

/// Rectangle a window covers on screen: its animated tile, else its tile.
fn drawn(surface: &Surface) -> Option<(Rect, Rect)> {
    surface
        .visual
        .map(|visual| (visual.tile, visual.visible()))
        .or(surface.rect.map(|rect| (rect, rect)))
}

/// Animation advance behaviour of the compositor.
pub(crate) trait AnimationAdvanceState {
    /// Whether any per-frame animation currently needs to advance.
    fn any_animation_active(&self) -> bool;
    /// Advances all animations to `now`. Called once before each draw.
    fn animate(&mut self, now: u64);
    fn advance_tracks(&mut self, now: u64);
    fn advance_ghosts(&mut self, now: u64);
    fn advance_fades(&mut self, now: u64);
}

impl AnimationAdvanceState for State {
    fn any_animation_active(&self) -> bool {
        self.white_ease_active()
            || self.session.idle.veil.fading()
            || self.render.anim.overview.visible()
            || self.render.anim.overview.animating()
            || self.render.anim.active()
    }

    fn animate(&mut self, now: u64) {
        self.advance_white_ease(now);
        self.advance_idle(now);
        self.advance_overview(now);

        if !self.render.anim.active() {
            return;
        }

        self.advance_session(now);
        self.advance_tracks(now);
        self.advance_ghosts(now);
        self.advance_fades(now);
        self.advance_preview(now);

        // A held peek still needs to reapply opacity over moving animation tracks.
        if self.render.anim.peek.shown() {
            self.advance_peek(now);
        }
    }

    fn advance_tracks(&mut self, now: u64) {
        let mut i = 0;
        let mut ids = crate::state::IdLookups::default();

        while i < self.render.anim.tracks.len() {
            let track = &self.render.anim.tracks[i];
            let (t, done) = track.clock.progress(now);
            let (id, kind, path) = (track.id, track.kind, track.path);
            let hold_until = track.hold_until;

            let Some(at) = ids.find(&self.surfaces, id) else {
                self.render.anim.tracks.swap_remove(i);
                continue;
            };
            let surface = &mut self.surfaces[at];

            let swipe = matches!(path, super::Path::Slide { clip: Some(_), .. });
            // A fullscreen change keeps its stretched last frame until the client
            // answers the new size, so the old buffer never sits at its old offset.
            let held =
                done && hold_until.is_some_and(|until| now < until) && surface.size.waiting();
            let finished =
                (done && !held) || (!swipe && hold_until.is_none() && self.model.fullscreen(id));

            let visual = if finished {
                None
            } else {
                path.visual(t, surface.rect)
            };

            if visual != surface.visual {
                let before = drawn(surface);
                surface.visual = visual;
                let after = drawn(surface);

                for (tile, area) in [before, after].into_iter().flatten() {
                    self.dirty.window(surface, tile, area);
                }
            }

            if finished {
                self.render.anim.tracks.swap_remove(i);
                self.trace.push(Event::Animation(kind, id, false));
            } else {
                i += 1;
            }
        }
    }

    fn advance_ghosts(&mut self, now: u64) {
        let mut i = 0;

        while i < self.render.anim.ghosts.len() {
            let ghost = &mut self.render.anim.ghosts[i];
            let (t, done) = ghost.clock.progress(now);

            let visual = if done { None } else { Some(ghost.visual(t)) };

            if visual != ghost.drawn {
                for v in [ghost.drawn, visual].into_iter().flatten() {
                    self.dirty.add(v.visible());
                }

                ghost.drawn = visual;
            }

            if done {
                let id = ghost.id;
                self.render.anim.ghosts.swap_remove(i);
                self.trace.push(Event::Animation("close", id, false));
            } else {
                i += 1;
            }
        }
    }

    fn advance_fades(&mut self, now: u64) {
        let mut i = 0;
        let mut ids = crate::state::IdLookups::default();

        while i < self.render.anim.fades.len() {
            let fade = &self.render.anim.fades[i];
            let (t, done) = fade.clock.progress(now);
            let (id, from, to) = (fade.id, fade.from, fade.to);

            let Some(at) = ids.find(&self.surfaces, id) else {
                self.render.anim.fades.swap_remove(i);
                continue;
            };
            let surface = &mut self.surfaces[at];

            let handle = fade.handle;
            let color = mix_color(from, to, t);
            if surface.active && surface.decoration.indicator.handle == handle {
                // A reversed fade can start between the two endpoints.
                let inactive = if handle {
                    surface.handle_target(false)
                } else {
                    surface.outline_color(false)
                };
                let contrast = |rgba: [u8; 4]| {
                    inactive
                        .iter()
                        .zip(rgba)
                        .map(|(&a, b)| u16::from(a.abs_diff(b)))
                        .sum::<u16>()
                };
                let strength = f32::from(contrast(color))
                    / f32::from(contrast(surface.decoration.outline.active).max(1));
                // Several switches may leave more than one previous mark fading.
                // Keep the strongest handoff until the indicator itself fades.
                let peak = &mut self.render.anim.indicator.strength;
                *peak = if surface.decoration.indicator.marked {
                    peak.max(strength)
                } else {
                    strength
                };
            }

            let shown = if handle {
                surface.decoration.indicator.handle_color
            } else {
                surface.decoration.border_color
            };

            if color != shown {
                if handle {
                    surface.decoration.indicator.handle_color = color;
                } else {
                    surface.decoration.border_color = color;
                }

                if surface.decoration.border
                    && let Some((r, _)) = drawn(surface)
                {
                    crate::render::outline::Outline::for_surface(surface, r)
                        .damage_mark(&mut self.dirty, handle);
                }
            }

            if done {
                self.render.anim.fades.swap_remove(i);
                self.trace.push(Event::Animation("focus", id, false));
            } else {
                i += 1;
            }
        }
    }
}

/// Straight RGBA color between `from` and `to` at progress `t`.
pub(super) fn mix_color(from: [u8; 4], to: [u8; 4], progress: f32) -> [u8; 4] {
    std::array::from_fn(|i| {
        let a = f32::from(from[i]);
        let b = f32::from(to[i]);

        (a + (b - a) * progress).round() as u8
    })
}
