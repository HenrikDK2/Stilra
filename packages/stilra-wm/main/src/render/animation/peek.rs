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
use crate::{
    animation::Visual,
    state::{State, Surface},
    trace::Event,
};

use wm_core::layout::Rect;

pub(crate) use wm_effects::LIFT_MAX;

/// Opacity in percent of a window fully faded for a peek.
const FADED: f32 = 8.0;

struct Owner {
    id: u32,
    /// Windows above the owner that overlapped it when the peek started.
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
    /// Windows whose `visual` the peek set.
    applied: Vec<u32>,
    /// Scratch buffers reused across `apply_peek` passes.
    ids_scratch: Vec<u32>,
    applied_scratch: Vec<u32>,
    lifted_scratch: Vec<u32>,
}

impl Peek {
    pub(super) fn active(&self) -> bool {
        self.owners.iter().any(|owner| owner.clock.is_some())
    }

    /// A peek is held or still fading: shortcuts that present a client image 1:1 stay off.
    pub(crate) fn shown(&self) -> bool {
        !self.owners.is_empty() || !self.applied.is_empty()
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

impl State {
    /// A mapped, visible, non-fullscreen toplevel on a shown workspace.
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

    /// Windows above `id` in the real stacking order that overlap `rect`.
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

    /// Peeks the toplevel `id` (`None` ends the peek). Windows that cannot or need
    /// not peek (fullscreen, minimized, another workspace, nothing above) end it.
    pub(crate) fn peek_window(&mut self, id: Option<u32>) {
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
                    let old = std::mem::take(&mut owner.covers);
                    owner.covers = covers.clone();
                    owner
                        .covers
                        .extend(old.into_iter().filter(|id| !covers.contains(id)));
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

        self.apply_peek();
    }

    /// Drops owners whose window can no longer peek (workspace switch, fullscreen, unmap).
    pub(crate) fn peek_validate(&mut self) {
        if !self.render.anim.peek.shown() {
            return;
        }

        let owners = std::mem::take(&mut self.render.anim.peek.owners);
        self.render.anim.peek.owners = owners
            .into_iter()
            .filter(|owner| self.peekable(owner.id).is_some())
            .collect();
        self.apply_peek();
    }

    pub(super) fn advance_peek(&mut self, now: u64) {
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

        self.apply_peek();
    }

    /// Writes the owners' levels into surface opacity and lift; damages what changed.
    fn apply_peek(&mut self) {
        let finished =
            |owner: &Owner| owner.level <= 0.0 && owner.to <= 0.0 && owner.clock.is_none();
        let Animations { peek, tracks, .. } = &mut self.render.anim;

        if peek.owners.is_empty() && peek.applied.is_empty() {
            return;
        }

        for owner in peek.owners.iter().filter(|owner| finished(owner)) {
            self.trace.push(Event::Animation("peek", owner.id, false));
        }

        peek.owners.retain(|owner| !finished(owner));

        let mut ids = std::mem::take(&mut peek.ids_scratch);
        ids.clear();
        ids.extend(
            peek.owners
                .iter()
                .flat_map(|owner| owner.covers.iter().copied())
                .chain(peek.applied.iter().copied()),
        );
        ids.sort_unstable();
        ids.dedup();
        let mut applied = std::mem::take(&mut peek.applied_scratch);
        applied.clear();
        let mut lookups = crate::state::IdLookups::default();

        for &id in &ids {
            let Some(at) = lookups.find(&self.surfaces, id) else {
                continue;
            };
            let surface = &mut self.surfaces[at];

            let tracked = tracks.iter().any(|track| track.id == id);
            let before = drawn(surface);
            let was = surface.visual;

            if let Some(rect) = surface.rect.filter(|_| peek.covered(id)) {
                let opacity = 100 - ((100.0 - FADED) * peek.fade(id)).round() as u8;

                let visual = match surface.visual.filter(|_| tracked) {
                    Some(track) => Visual {
                        opacity: (u16::from(track.opacity) * u16::from(opacity) / 100) as u8,
                        ..track
                    },
                    None => Visual {
                        tile: rect,
                        clip: None,
                        base: rect,
                        opacity,
                        stretch: false,
                    },
                };

                if surface.visual != Some(visual) {
                    surface.visual = Some(visual);
                }

                applied.push(id);
            // perf-ok: small bounded `applied`; linear scan beats building an index
            } else if peek.applied.contains(&id) && !tracked {
                surface.visual = None;
            }

            let after = drawn(surface);

            if before != after || was != surface.visual {
                for (tile, area) in [before, after].into_iter().flatten() {
                    self.dirty.window(surface, tile, area);
                }
            }
        }

        peek.ids_scratch = ids;
        let old_applied = std::mem::replace(&mut peek.applied, applied);
        peek.applied_scratch = old_applied;
        let mut lifted = std::mem::take(&mut peek.lifted_scratch);
        lifted.clear();
        lifted.extend(
            peek.owners
                .iter()
                .filter(|owner| owner.level >= 1.0 && owner.to >= 1.0)
                .map(|owner| owner.id),
        );

        self.assign_lift(&lifted);
        self.render.anim.peek.lifted_scratch = lifted;
    }

    /// Ranks every surface of the lifted windows' trees (toplevel, subsurfaces, popups).
    fn assign_lift(&mut self, lifted: &[u32]) {
        let index = crate::state::SurfaceIndex::build(&self.surfaces);

        for i in 0..self.surfaces.len() {
            let s = &self.surfaces[index.root(&self.surfaces, i)];
            // perf-ok: small bounded `lifted`; linear scan beats building an index
            let rank = lifted
                .iter()
                .position(|id| *id == s.id)
                .map_or(0, |index| index as u8 + 1);

            if self.surfaces[i].order.lift != rank {
                self.surfaces[i].order.lift = rank;

                if let Some(rect) = self.surfaces[i].rect {
                    self.dirty.add(rect);
                }
            }
        }
    }
}
