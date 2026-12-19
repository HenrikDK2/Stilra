//! Where animations start: first buffer, unmap, arrangement and focus changes.

use super::{
    Animations, Fade, Ghost, HOLD_NS, Track,
    path::{Path, ZOOM},
};

use crate::{
    render::Damage,
    state::{State, Surface},
    trace::Event,
};

use wm_core::layout::Rect;

/// What one arrangement changed for every window.
pub(crate) struct LayoutChange {
    now: u64,
    switched: bool,
    slide: Option<WorkspaceSlide>,
    /// Tiles may animate: no interactive move or resize follows the pointer.
    retile: bool,
}

struct WorkspaceSlide {
    distance: i32,
    offset: i32,
    clip: Rect,
}

/// Toplevels animate; layer, popup and child surfaces do not.
fn window(surface: &Surface) -> bool {
    (surface.top.is_some() || surface.x.window.is_some()) && surface.layer.is_none()
}

impl Animations {
    /// Called once at the start of an arrangement.
    pub(crate) fn layout_change(&mut self, workspace: usize, dragging: bool) -> LayoutChange {
        let swipe = self.swipe.take_commit();
        let switched = workspace != self.workspace;
        let slide = swipe
            .filter(|_| switched)
            .map(|(offset, clip)| WorkspaceSlide {
                distance: if workspace > self.workspace {
                    clip.w
                } else {
                    -clip.w
                },
                offset,
                clip,
            });
        self.workspace = workspace;

        LayoutChange {
            now: stilra_sys::time::monotonic_ns(),
            switched,
            slide,
            retile: !dragging && !switched,
        }
    }

    /// Starts a slide or retile when a window's tile changes. Returns the kind
    /// of a started track, which needs the window's pixels in its own storage.
    pub(crate) fn relayout(
        &mut self,
        surface: &mut Surface,
        (rect, border): (Option<Rect>, bool),
        floating: bool,
        change: &LayoutChange,
        dirty: &mut Damage,
    ) -> Option<&'static str> {
        if !window(surface) {
            return None;
        }

        if change.switched && change.slide.is_none() && (surface.rect != rect || rect.is_none()) {
            // Drop motion before hiding or showing a window, including a slide
            // still drawing an outgoing window from an earlier swipe.
            self.tracks.retain(|track| track.id != surface.id);

            if let Some(visual) = surface.visual.take() {
                dirty.window(surface, visual.tile, visual.visible());
            }

            return None;
        }

        if surface.rect == rect {
            return None;
        }

        let mut full_change = false;
        let (path, kind, motion) = match (surface.rect, rect, change.slide.as_ref()) {
            (Some(old), None, Some(slide)) => {
                let path = Path::Slide {
                    from: slide.offset,
                    to: -slide.distance,
                    base: Some(old),
                    clip: Some(slide.clip),
                };

                (path, "workspace", self.settings.workspace)
            }
            (None, Some(_), Some(slide)) => {
                let path = Path::Slide {
                    from: slide.distance + slide.offset,
                    to: 0,
                    base: None,
                    clip: Some(slide.clip),
                };

                (path, "workspace", self.settings.workspace)
            }
            // A fullscreen change flips the border: the window grows from its old
            // content, or shrinks back, like any retile.
            (Some(old), Some(_), _) if change.retile && border != surface.border => {
                let old = if surface.border {
                    old.inset_by(surface.border_width())
                } else {
                    old
                };
                let from = surface.visual.map_or(old, |v| v.tile);
                full_change = true;
                (Path::Move { from }, "retile", self.settings.retile)
            }
            (Some(old), Some(_), _) if change.retile && border == surface.border && !floating => {
                let from = surface.visual.map_or(old, |v| v.tile);
                (Path::Move { from }, "retile", self.settings.retile)
            }

            _ => return None,
        };

        let clock = self.clock(motion, change.now)?;
        let hold_until =
            full_change.then(|| clock.start + clock.duration + HOLD_NS / u64::from(self.scale));

        self.start(Track {
            id: surface.id,
            kind,
            clock,
            path,
            hold_until,
        });

        Some(kind)
    }

    /// Fades the border to the color of the new focus state. Returns whether a
    /// fade started.
    pub(crate) fn focus(
        &mut self,
        surface: &mut Surface,
        active: bool,
        change: &LayoutChange,
        dirty: &mut crate::render::Damage,
    ) -> bool {
        let border = self.retarget(surface, active, change, dirty, false);
        let handle = self.retarget(surface, active, change, dirty, true);

        border || handle
    }

    /// Fades the border or handle toward the target of the new focus and
    /// indicator state. Does nothing when it already heads there.
    fn retarget(
        &mut self,
        surface: &mut Surface,
        active: bool,
        change: &LayoutChange,
        dirty: &mut crate::render::Damage,
        handle: bool,
    ) -> bool {
        let (to, shown) = if handle {
            (surface.handle_target(active), surface.handle_color)
        } else {
            (surface.outline_color(active), surface.border_color)
        };
        let heading = self
            .fades
            .iter()
            .find(|f| f.id == surface.id && f.handle == handle)
            .map_or(shown, |f| f.to);

        if heading == to {
            return false;
        }

        self.fades
            .retain(|f| !(f.id == surface.id && f.handle == handle));

        // A reversal before the first color change needs no more frame ticks.
        if shown == to {
            return false;
        }

        match self.clock(self.settings.focus, change.now) {
            Some(clock) if surface.border && window(surface) => {
                // Transfer more than half the contrast on the first draw so the
                // new mark wins immediately. Keep the shown color untouched until
                // then so a reversal before paint cancels without a flash.
                let from = if surface.marked {
                    super::advance::mix_color(shown, to, 0.55)
                } else {
                    // Hiding the indicator (e.g. timeout) uses the full fade.
                    shown
                };

                self.fades.push(Fade {
                    id: surface.id,
                    clock,
                    from,
                    to,
                    handle,
                });

                true
            }
            _ => {
                if handle {
                    surface.handle_color = to;
                } else {
                    surface.border_color = to;
                }

                if surface.border
                    && let Some(rect) = surface.visual.map(super::Visual::visible).or(surface.rect)
                {
                    crate::render::outline::Outline::for_surface(surface, rect)
                        .damage_mark(dirty, handle);
                }

                false
            }
        }
    }
}

impl State {
    /// Drop all desktop visuals before drawing the first locked frame.
    pub(crate) fn cancel_animations_for_lock(&mut self) {
        self.render.anim.tracks.clear();
        self.render.anim.ghosts.clear();
        self.render.anim.session.clear();
        self.render.anim.fades.clear();
        self.render.anim.preview = Default::default();

        for surface in &mut self.surfaces {
            surface.visual = None;
            surface.border_color = surface.outline_color(false);
        }
    }

    /// Starts the open animation at a window's first buffer.
    pub(crate) fn animate_open(&mut self, id: u32) {
        if self.session_lock.locked() || self.model.fullscreen(id) {
            return;
        }

        let now = stilra_sys::time::monotonic_ns();

        let Some(clock) = self.render.anim.clock(self.render.anim.settings.open, now) else {
            return;
        };

        let path = Path::Zoom {
            from: ZOOM,
            to: 1.0,
            fade_in: true,
            base: None,
        };

        self.render.anim.start(Track {
            id,
            kind: "open",
            clock,
            path,
            hold_until: None,
        });
        self.trace.push(Event::Animation("open", id, true));
    }

    /// Keeps a closing window's last buffer for the close animation. Call
    /// before the surface drops its pixels.
    pub(crate) fn animate_close(&mut self, index: usize) {
        let surface = &mut self.surfaces[index];
        let id = surface.id;

        self.render.anim.tracks.retain(|track| track.id != id);

        // The closing snapshot owns the pixels. Stop drawing the live surface
        // at its last animated position, even when it closes without a snapshot.
        if let Some(visual) = surface.visual.take() {
            self.dirty.window(surface, visual.tile, visual.visible());
        }

        let excluded = self.capture.exclude.hides(id)
            || self
                .capture
                .exclude
                .mode(&self.surfaces[index], &self.surfaces)
                .is_some();
        let surface = &self.surfaces[index];
        let eligible = window(surface)
            && surface.held.is_none()
            && !self.model.fullscreen(id)
            && !excluded
            && self.drag.as_ref().is_none_or(|drag| drag.id != id);

        let mut decision = stilra_trace::profile::span!(
            "close-decision",
            [
                id.into(),
                surface.commit_generation,
                u64::from(surface.lazy),
                u64::from(surface.rect.is_some()) + 1
            ]
        );
        let Some(base) = surface.rect.filter(|_| eligible) else {
            return;
        };

        let now = stilra_sys::time::monotonic_ns();

        // Checked first: with animations off nothing reads the pixels back.
        if self
            .render
            .anim
            .clock(self.render.anim.settings.close, now)
            .is_none()
        {
            if let Some(span) = &mut decision {
                span.set_arg(3, 4);
            }
            return;
        }

        if let Some(span) = &mut decision {
            span.set_arg(3, 3);
        }
        if self
            .capture
            .exclude
            .mode(&self.surfaces[index], &self.surfaces)
            .is_some()
        {
            return;
        }

        self.materialize_pixels(index, crate::profile::storage::Read::Close);
        let surface = &mut self.surfaces[index];
        surface.materialize_scaled_pixels();
        // The animation starts once the snapshot exists: reading a textured-only
        // window's pixels back takes time that must not come out of its close animation.
        let now = stilra_sys::time::monotonic_ns();

        let Some(clock) = self.render.anim.clock(self.render.anim.settings.close, now) else {
            return;
        };

        let surface = &mut self.surfaces[index];

        if !crate::render::animated::Picture::of(surface, base).complete() {
            return;
        }

        let path = Path::Zoom {
            from: 1.0,
            to: ZOOM,
            fade_in: false,
            base: Some(base),
        };

        self.render
            .anim
            .ghosts
            .push(Ghost::take(surface, clock, path));
        self.trace.push(Event::Animation("close", id, true));
    }
}
