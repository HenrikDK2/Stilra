//! Where animations start: first buffer, unmap, arrangement and focus changes.

use wm_state::anim::{Animations, Fade, HOLD_NS, Track};
use wm_view_model::animation_path::{Path, ZOOM};

use wm_core_api::damage::Damage;
use wm_state::{State, Surface};
use wm_trace_model::Event;

use wm_core_api::layout::Rect;

/// What one arrangement changed for every window.
pub struct LayoutChange {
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
pub fn window(surface: &Surface) -> bool {
    (surface.window.toplevel.is_some() || surface.x.window.is_some())
        && surface.layer_shell.role.is_none()
}

/// Where animations start.
pub trait AnimationHooks {
    /// Called once at the start of an arrangement.
    fn layout_change(&mut self, workspace: usize, dragging: bool) -> LayoutChange;

    /// Starts a slide or retile when a window's tile changes. Returns the kind
    /// of a started track, which needs the window's pixels in its own storage.
    fn relayout(
        &mut self,
        surface: &mut Surface,
        target: (Option<Rect>, bool),
        floating: bool,
        change: &LayoutChange,
        dirty: &mut Damage,
    ) -> Option<&'static str>;

    /// Fades the border to the color of the new focus state. Returns whether a
    /// fade started.
    fn focus(
        &mut self,
        surface: &mut Surface,
        state: (bool, bool),
        change: &LayoutChange,
        dirty: &mut wm_core_api::damage::Damage,
    ) -> bool;

    /// Fades the border or handle toward the target of the new focus and
    /// indicator state. Does nothing when it already heads there.
    fn retarget(
        &mut self,
        surface: &mut Surface,
        active: bool,
        change: &LayoutChange,
        dirty: &mut wm_core_api::damage::Damage,
        handle: bool,
    ) -> bool;
}

impl AnimationHooks for Animations {
    /// Called once at the start of an arrangement.
    fn layout_change(&mut self, workspace: usize, dragging: bool) -> LayoutChange {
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
    fn relayout(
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
            (Some(old), Some(_), _) if change.retile && border != surface.decoration.border => {
                let old = if surface.decoration.border {
                    old.inset_by(surface.border_width())
                } else {
                    old
                };
                let from = surface.visual.map_or(old, |v| v.tile);
                full_change = true;
                (Path::Move { from }, "retile", self.settings.retile)
            }
            (Some(old), Some(_), _)
                if change.retile && border == surface.decoration.border && !floating =>
            {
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
    fn focus(
        &mut self,
        surface: &mut Surface,
        (active, marked): (bool, bool),
        change: &LayoutChange,
        dirty: &mut wm_core_api::damage::Damage,
    ) -> bool {
        surface.decoration.indicator.marked = marked;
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
        dirty: &mut wm_core_api::damage::Damage,
        handle: bool,
    ) -> bool {
        let (to, shown) = if handle {
            (
                surface.handle_target(active),
                surface.decoration.indicator.handle_color,
            )
        } else {
            (
                surface.outline_color(active),
                surface.decoration.border_color,
            )
        };
        let heading = self
            .fades
            .iter()
            .find(|f| f.id == surface.id && f.handle == handle)
            .map_or(shown, |f| f.to);

        // An existing slow hide must yield to the new mark immediately.
        let handing_off =
            surface.active && !active && surface.decoration.indicator.marked && shown != to;
        if heading == to && !handing_off {
            return false;
        }

        self.fades
            .retain(|f| !(f.id == surface.id && f.handle == handle));

        // A reversal before the first color change needs no more frame ticks.
        if shown == to {
            return false;
        }

        match self.clock(self.settings.focus, change.now) {
            Some(clock) if surface.decoration.border && window(surface) => {
                // A transfer must beat the outgoing mark on the first frame. A Mod
                // press can mark every surface before the first draw, so scale the
                // incoming step to the contrast actually shown, not the target.
                let seed = match (surface.decoration.indicator.marked, active) {
                    (false, _) => 0.0,
                    (true, false) => 0.55,
                    (true, true) => (0.55 * self.indicator.strength).clamp(0.10, 0.55),
                };
                // Keep the displayed color untouched until the first draw so a
                // reversal before paint can still cancel without a flash.
                let from = crate::animation::advance::mix_color(shown, to, seed);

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
                if active && surface.decoration.indicator.handle == handle && window(surface) {
                    self.indicator.strength = if surface.decoration.indicator.marked {
                        1.0
                    } else {
                        0.0
                    };
                }
                if handle {
                    surface.decoration.indicator.handle_color = to;
                } else {
                    surface.decoration.border_color = to;
                }

                if surface.decoration.border
                    && let Some(rect) = surface
                        .visual
                        .map(wm_view_model::animation_path::Visual::visible)
                        .or(surface.rect)
                {
                    wm_state::Outline::for_surface(surface, rect).damage_mark(dirty, handle);
                }

                false
            }
        }
    }
}

/// Animation hooks behaviour of the compositor.
pub trait AnimationHooksState {
    /// Drop all desktop visuals before drawing the first locked frame.
    fn cancel_animations_for_lock(&mut self);
    /// Starts the open animation at a window's first buffer.
    fn animate_open(&mut self, id: u32);
}

impl AnimationHooksState for State {
    fn cancel_animations_for_lock(&mut self) {
        self.render.anim.tracks.clear();
        self.render.anim.ghosts.clear();
        self.render.anim.session.clear();
        self.render.anim.panel_fades.clear();
        self.render.anim.fades.clear();
        self.render.anim.preview = Default::default();
        self.render.anim.peek = Default::default();

        for surface in &mut self.surfaces {
            surface.visual = None;
            surface.order.lift = 0;
            surface.decoration.border_color = surface.outline_color(false);
        }
    }

    fn animate_open(&mut self, id: u32) {
        if self.session.lock.locked() || self.model.fullscreen(id) {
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
}

pub mod close;
