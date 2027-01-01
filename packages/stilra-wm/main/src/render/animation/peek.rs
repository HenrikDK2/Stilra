//! Dock-preview peek: windows above the hovered one fade out and it is drawn in
//! place on top, with real stacking, focus and geometry untouched.
//!
//! Each peeked window (`Owner`) carries a level that eases between 0 and 1 on the
//! `focus` motion and is retargeted from where it is, so a quick hover A -> B ->
//! out never snaps. A window covering an owner fades by the highest level of the
//! owners it covers: the owner shows through its covers while they fade, and is
//! lifted (`Surface::lift`, drawn on top at full opacity) only while the peek is
//! held at level 1, so the order flips between fading phases, not mid-fade. The
//! flip changes the owner's overlap by at most `FADED` percent of the cover.
//! Faded covers draw through the animated `Visual` opacity, which also keeps them
//! out of occlusion culling and direct scanout.
//! Behavior: `docs/usage/panel.md` `# Dock window previews`.

use super::{Animations, Clock};
use crate::animation::Visual;
use crate::state::{State, Surface, SurfaceIndex};
use crate::trace::Event;
use std::collections::HashMap;

use wm_core::layout::Rect;

pub(crate) use wm_effects::LIFT_MAX;

/// Opacity in percent of a window fully faded for a peek.
const FADED: f32 = 8.0;

struct Owner {
    id: u32,
    /// Windows currently covering the owner, in real stacking order.
    covers: Vec<u32>,
    from: f32,
    level: f32,
    to: f32,
    clock: Option<Clock>,
}

#[derive(Default)]
pub(crate) struct Peek {
    /// Lift order, lowest first.
    owners: Vec<Owner>,
    applied: HashMap<u32, (Option<Visual>, Visual)>,
    applied_scratch: HashMap<u32, (Option<Visual>, Visual)>,
    lifted: Vec<u32>,
    index: SurfaceIndex,
}

impl Peek {
    pub(super) fn active(&self) -> bool {
        self.owners.iter().any(|owner| owner.clock.is_some())
    }

    /// A peek is held or still fading: shortcuts that present a client image 1:1 stay off.
    pub(crate) fn shown(&self) -> bool {
        !self.owners.is_empty() || !self.applied.is_empty() || !self.lifted.is_empty()
    }

    fn level(&self, id: u32) -> f32 {
        self.owners
            .iter()
            .find(|owner| owner.id == id)
            .map_or(0.0, |owner| owner.level)
    }

    /// How far the peeks fade `id`: 0 = untouched, 1 = fully faded.
    fn fade(&self, id: u32) -> f32 {
        self.owners
            .iter()
            .filter(|owner| owner.id != id && owner.covers.contains(&id))
            .map(|owner| owner.level)
            .fold(0.0, f32::max)
            * (1.0 - self.level(id))
    }

    fn covered(&self, id: u32) -> bool {
        self.owners
            .iter()
            .any(|owner| owner.id != id && owner.level > 0.0 && owner.covers.contains(&id))
    }
}

/// Where `surface` is drawn this frame.
fn drawn(surface: &Surface) -> Option<(Rect, Rect)> {
    surface
        .visual
        .map(|visual| (visual.tile, visual.visible()))
        .or(surface.rect.map(|rect| (rect, rect)))
}

/// Animation peek behaviour of the compositor.
pub(crate) trait AnimationPeekState {
    /// A mapped, visible, non-fullscreen toplevel on a shown workspace.
    fn peekable(&self, id: u32) -> Option<Rect>;
    /// Windows above `id` in the real stacking order that overlap `rect`.
    fn peek_covers(&self, id: u32, rect: Rect) -> Vec<u32>;
    /// Peeks the toplevel `id` (`None` ends the peek). Windows that cannot or need
    /// not peek (fullscreen, minimized, another workspace, nothing above) end it.
    fn peek_window(&mut self, id: Option<u32>);
    /// Drops owners whose window can no longer peek (workspace switch, fullscreen, unmap).
    fn peek_validate(&mut self);
    fn advance_peek(&mut self, now: u64);
    /// Writes the owners' levels into surface opacity and lift; damages what changed.
    fn apply_peek(&mut self, advanced_tracks: bool);
}

impl AnimationPeekState for State {
    fn peekable(&self, id: u32) -> Option<Rect> {
        let surface = self.surfaces.iter().find(|s| s.id == id)?;
        let window = (surface.window.toplevel.is_some() || surface.x.window.is_some())
            && surface.layer_shell.role.is_none();

        (window
            && surface.mapped
            && !self.model.fullscreen(id)
            && !self.model.minimized(id)
            && !self.session.lock.locked())
        .then_some(surface.rect)
        .flatten()
    }

    fn peek_covers(&self, id: u32, rect: Rect) -> Vec<u32> {
        let mut order: Vec<&Surface> = self
            .surfaces
            .iter()
            .filter(|s| s.order.layer == 0 && s.order.root.is_none() && s.rect.is_some())
            .collect();
        // perf-ok: floating stack of one peeking window; skipped for tiled ones.
        let floating = self.model.stack().filter_map(|id| {
            self.surfaces
                .iter()
                .find(|s| s.id == id && s.rect.is_some())
        });
        order.extend(floating);

        order
            .into_iter()
            .skip_while(|s| s.id != id)
            .skip(1)
            .filter(|s| {
                (s.window.toplevel.is_some() || s.x.window.is_some())
                    && s.layer_shell.role.is_none()
                    && s.rect
                        .is_some_and(|other| other.clip(rect).w > 0 && other.clip(rect).h > 0)
            })
            .map(|s| s.id)
            .collect()
    }

    fn peek_window(&mut self, id: Option<u32>) {
        let wanted = id.and_then(|id| {
            let rect = self.peekable(id)?;
            let covers = self.peek_covers(id, rect);

            (!covers.is_empty()).then_some((id, rect, covers))
        });
        let now = stilra_sys::time::monotonic_ns();
        let clock = self.render.anim.clock(self.render.anim.settings.focus, now);
        let peek = &mut self.render.anim.peek;

        for owner in &mut peek.owners {
            let goal = match &wanted {
                Some((id, _, covers)) if *id == owner.id => {
                    owner.covers.clone_from(covers);
                    1.0
                }
                _ => 0.0,
            };

            if owner.to != goal {
                owner.from = owner.level;
                owner.to = goal;
                owner.clock = clock;

                if clock.is_none() {
                    owner.level = goal;
                }
            }
        }

        if let Some((id, rect, covers)) = wanted {
            if !peek.owners.iter().any(|owner| owner.id == id) {
                peek.owners.push(Owner {
                    id,
                    covers,
                    from: 0.0,
                    level: if clock.is_some() { 0.0 } else { 1.0 },
                    to: 1.0,
                    clock,
                });
                self.trace.push(Event::Animation("peek", id, true));
            }

            self.dirty.add(rect);
        }

        // The oldest fading owner makes room.
        while self.render.anim.peek.owners.len() > usize::from(LIFT_MAX) {
            self.render.anim.peek.owners.remove(0);
        }

        self.apply_peek(false);
    }

    fn peek_validate(&mut self) {
        if !self.render.anim.peek.shown() {
            return;
        }

        let owners = std::mem::take(&mut self.render.anim.peek.owners);
        self.render.anim.peek.owners = owners
            .into_iter()
            .filter_map(|mut owner| {
                let area = self.peekable(owner.id)?;
                owner.covers = self.peek_covers(owner.id, area);
                (!owner.covers.is_empty()).then_some(owner)
            })
            .collect();
        self.apply_peek(false);
    }

    fn advance_peek(&mut self, now: u64) {
        for owner in &mut self.render.anim.peek.owners {
            if let Some(clock) = owner.clock {
                let (t, done) = clock.progress(now);
                owner.level = owner.from + (owner.to - owner.from) * t;

                if done {
                    owner.level = owner.to;
                    owner.clock = None;
                }
            }
        }

        self.apply_peek(true);
    }

    fn apply_peek(&mut self, advanced_tracks: bool) {
        let finished =
            |owner: &Owner| owner.level <= 0.0 && owner.to <= 0.0 && owner.clock.is_none();
        let Animations { peek, tracks, .. } = &mut self.render.anim;

        if !peek.shown() {
            return;
        }

        for owner in peek.owners.iter().filter(|owner| finished(owner)) {
            self.trace.push(Event::Animation("peek", owner.id, false));
        }

        peek.owners.retain(|owner| !finished(owner));

        peek.lifted.clear();
        peek.lifted.extend(
            peek.owners
                .iter()
                .filter(|owner| owner.level >= 1.0 && owner.to >= 1.0)
                .map(|owner| owner.id),
        );
        peek.index.rebuild(&self.surfaces);
        let mut next = std::mem::take(&mut peek.applied_scratch);
        next.clear();

        for at in 0..self.surfaces.len() {
            let root = self.surfaces[peek.index.root(&self.surfaces, at)].id;
            let surface = &mut self.surfaces[at];
            let id = surface.id;
            // perf-ok: held lift ranks are bounded by LIFT_MAX.
            let rank = peek
                .lifted
                .iter()
                .position(|&id| id == root)
                .map_or(0, |index| index as u8 + 1);
            let old_rank = std::mem::replace(&mut surface.order.lift, rank);
            let before = drawn(surface);
            let was = surface.visual;
            let previous = peek.applied.remove(&id);
            let base_visual = match previous {
                Some((before, after))
                    if was == Some(after)
                        && !(advanced_tracks && tracks.iter().any(|track| track.id == id)) =>
                {
                    before
                }
                _ => was,
            };

            if let Some(rect) = surface.rect.filter(|_| peek.covered(root)) {
                let opacity = 100 - ((100.0 - FADED) * peek.fade(root)).round() as u8;
                let base = base_visual.unwrap_or(Visual {
                    tile: rect,
                    base: rect,
                    clip: None,
                    opacity: 100,
                    stretch: false,
                });
                let visual = Visual {
                    opacity: (u16::from(base.opacity) * u16::from(opacity) / 100) as u8,
                    ..base
                };
                next.insert(id, (base_visual, visual));
                surface.visual = Some(visual);
            } else {
                surface.visual = base_visual;
            }

            let after = drawn(surface);

            if before != after || was != surface.visual || old_rank != rank {
                for (tile, area) in [before, after].into_iter().flatten() {
                    self.dirty.window(surface, tile, area);
                }
            }
        }

        peek.applied_scratch = std::mem::replace(&mut peek.applied, next);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
