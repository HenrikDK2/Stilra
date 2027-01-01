use super::{State, Surface};
use crate::commit::hints::HintsSurfaceOps as _;
use crate::render::frame_callbacks::occlusion::FrameCallbacksOcclusionState as _;
use crate::render::hdr_surface::shown::HdrShownState;
use crate::render::presentation::{PresentationState as _, PresentationSurface as _};
use crate::render::views::frame::ViewsFrameState as _;
use crate::render::white_ease::WhiteEaseState as _;
use crate::state::access::AccessState as _;
use crate::window_management::window::WindowSurface as _;
use std::sync::OnceLock;
use wm_core::layout::Rect;

#[inline]
pub(crate) fn verify_fast_path() -> bool {
    static VERIFY: OnceLock<bool> = OnceLock::new();

    if !stilra_sys::test_switch::ENABLED {
        return false;
    }

    *VERIFY.get_or_init(|| stilra_sys::test_var!("WM_TEST_VERIFY_COMMIT").is_some_and(|v| v == "1"))
}

pub(crate) mod occlusion;
pub(crate) mod overdue;

/// A 64-bit multiplicative hash of the occlusion inputs.
#[derive(Default)]
struct Mix(u64);

impl Mix {
    fn add(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }

    fn rect(&mut self, rect: Option<Rect>) {
        match rect {
            Some(r) => {
                self.add(1);
                self.add(r.x as u64 ^ (r.y as u64) << 32);
                self.add(r.w as u64 ^ (r.h as u64) << 32);
            }
            None => self.add(0),
        }
    }
}

/// Frame callbacks behaviour of the surface.
pub(crate) trait FrameCallbacksSurface {
    /// Eligibility now; `hidden` must be the sorted set returned by `occluded_ids`.
    fn callback_visible(&self, hidden: &[u32], overview: bool, pointer: bool) -> bool;
}

impl FrameCallbacksSurface for Surface {
    fn callback_visible(&self, hidden: &[u32], overview: bool, pointer: bool) -> bool {
        overview && self.mapped
            || pointer
            || self.rect.is_some() && hidden.binary_search(&self.id).is_err()
    }
}

/// Pending frame-clock work returned by [`State::pending_callback_check`], carrying
/// any `occluded_ids()` buffer computed during the check so vblank arming reuses it.
pub(crate) struct PendingCallbacks {
    /// True when no buffer releases, commit timing, or presentation feedback need a full flip.
    pub(crate) callbacks_only: bool,
    /// Sorted occluded surface IDs when already computed by the check.
    pub(crate) hidden: Option<Vec<u32>>,
}

impl PendingCallbacks {
    /// Return any carried occlusion buffer to `state`'s scratch pool.
    pub(crate) fn recycle(self, state: &State) {
        if let Some(hidden) = self.hidden {
            state.callbacks.occlusion.recycle(hidden);
        }
    }
}

/// Frame callbacks behaviour of the compositor.
pub trait FrameCallbacksState {
    fn pending_callbacks(&self) -> bool;
    /// Single-pass check for pending frame callbacks, animations, releases, or feedback.
    /// Avoids computing `occluded_ids()` when zero placed surfaces wait on callbacks, and
    /// hands any computed occlusion set to the caller so vblank arming never scans twice.
    fn pending_callback_check(&self) -> Option<PendingCallbacks>;
    /// Sorted ids of surfaces with frame callbacks waiting that nothing of can show: opaque
    /// surfaces above cover their whole image. A throttled surface gets its callbacks on
    /// the frame that uncovers it, because uncovering is damage, or once `overdue`. Partially visible,
    /// captured, animated and translucent-covered surfaces keep their callbacks.
    ///
    /// The occluded set of all placed surfaces is cached between frames while nothing it
    /// depends on changes (`Occlusion`), so a callback loop does not rebuild it per draw.
    ///
    /// Pass the result to `Occlusion::recycle` when done with it.
    fn occluded_ids(&self) -> Vec<u32>;
    /// Effective cover and paint-order inputs of placed surfaces.
    fn occlusion_key(&self) -> u64;
    fn callbacks(&mut self, headless_hz: Option<u32>);
}

impl FrameCallbacksState for State {
    fn pending_callbacks(&self) -> bool {
        match self.pending_callback_check() {
            Some(check) => {
                check.recycle(self);
                true
            }
            None => false,
        }
    }

    fn pending_callback_check(&self) -> Option<PendingCallbacks> {
        if self.sync.release.pending() {
            return Some(PendingCallbacks {
                callbacks_only: false,
                hidden: None,
            });
        }

        let mut need_frame =
            // Running animations advance on the frame clock.
            self.render.anim.active()
            || self.white_ease_active()
            || self.session.idle.veil.fading();
        let mut callbacks_only = true;
        let overview = self.render.anim.overview.visible();
        let cursor = self.pointer.cursor.surface();
        let scope = self.frame_scope();
        let mut waiting_placed = 0;

        for surface in &self.surfaces {
            let is_cursor = cursor == Some(&surface.obj);
            let shown_as_surface = scope.shows(surface, false);
            let shown = if is_cursor {
                scope.shows(surface, true)
            } else {
                shown_as_surface
            };

            let timing_or_feedback =
                surface.rect.is_some() && (surface.frames.timing.ready || surface.ready_feedback());

            if timing_or_feedback && shown_as_surface {
                callbacks_only = false;
            }

            if !shown {
                continue;
            }

            if surface.frames.completed > 0 || timing_or_feedback {
                need_frame = true;
            } else if surface.rect.is_some() {
                waiting_placed += usize::from(surface.frames.committed > 0);
            } else if surface.frames.committed > 0 && (overview && surface.mapped || is_cursor) {
                need_frame = true;
            }

            if need_frame && !callbacks_only {
                return Some(PendingCallbacks {
                    callbacks_only: false,
                    hidden: None,
                });
            }
        }

        if need_frame {
            return Some(PendingCallbacks {
                callbacks_only,
                hidden: None,
            });
        }

        if waiting_placed == 0 {
            return None;
        }

        let hidden = self.occluded_ids();
        // `occluded_ids` contains only placed surfaces with callbacks waiting.
        let covered = if self.views.several() {
            self.surfaces
                .iter()
                .filter(|surface| scope.shows(surface, false))
                .filter(|surface| hidden.binary_search(&surface.id).is_ok())
                .count()
        } else {
            hidden.len()
        };

        if covered < waiting_placed {
            Some(PendingCallbacks {
                callbacks_only,
                hidden: Some(hidden),
            })
        } else {
            self.callbacks.occlusion.recycle(hidden);
            None
        }
    }

    fn occluded_ids(&self) -> Vec<u32> {
        let mut hidden = self.callbacks.occlusion.scratch.take();
        hidden.clear();

        if self.render.anim.moving() || self.render.anim.active() {
            return hidden;
        }

        let waiting = |surface: &&Surface| surface.rect.is_some() && surface.frames.committed > 0;

        if !self.surfaces.iter().any(|surface| waiting(&surface)) {
            return hidden;
        }

        // PERF: P-occlusion-dirty-cache — all occlusion inputs are hashed in `occlusion_key`,
        // so dirty frames (e.g. 120 Hz scrolling/drawing) hit the cache instead of rebuilding
        // `occluded_where` on every frame; see `dirty_frames_hit_occlusion_cache_without_rebuilding`.
        let key = self.occlusion_key();
        let mut cache = self.callbacks.occlusion.cached.borrow_mut();

        if cache.as_ref().is_none_or(|(cached, _)| *cached != key) {
            let mut all: Vec<_> = self
                .occluded_where(|surface| surface.rect.is_some())
                .collect();
            all.sort_unstable();
            *cache = Some((key, all));
        }

        let all = &cache.as_ref().unwrap().1;
        hidden.extend(
            self.surfaces
                .iter()
                .filter(waiting)
                .filter(|surface| all.binary_search(&surface.id).is_ok())
                .map(|surface| surface.id),
        );
        hidden.sort_unstable();

        if verify_fast_path() {
            let mut expected = self.occluded_where(waiting).collect::<Vec<_>>();
            expected.sort_unstable();
            assert_eq!(hidden, expected, "cached occlusion is stale");
        }

        hidden
    }

    fn occlusion_key(&self) -> u64 {
        let bounds = self.bounds();
        let mut key = Mix::default();
        key.add(self.callbacks.occlusion.commits);
        key.add(u64::from(self.render.effects_enabled));
        key.rect(Some(bounds));

        for output in self
            .outputs
            .iter()
            .filter(|output| self.session.idle.outputs_off.contains(&output.id))
        {
            key.add(u64::from(output.id) | 1 << 40);
            key.rect(Some(output.canvas));
        }

        for id in self.model.stack() {
            key.add(u64::from(id) | 1 << 41);
        }

        for surface in &self.surfaces {
            let content = surface.content();
            key.add(u64::from(surface.id));
            key.rect(surface.rect);
            key.rect(Some(content));
            key.rect(Some(surface.buffer_rect_in(content)));
            key.add(surface.order.layer as u64);
            key.add(surface.order.root.map_or(0, u64::from));
            key.add(
                u64::from(surface.mapped)
                    | u64::from(surface.image.alpha) << 1
                    | u64::from(surface.visual.is_some()) << 2
                    | u64::from(surface.decoration.border) << 3
                    | u64::from(surface.order.root.is_some()) << 4
                    | u64::from(self.capture.watches_surface(surface.id)) << 5
                    | u64::from(self.capture.exclude.hides(surface.id)) << 6
                    | u64::from(self.overlay_shows(surface.id)) << 7
                    | u64::from(surface.decoration.border_color[3]) << 8
                    | u64::from(surface.order.lift) << 16
                    | u64::from(surface.full_opacity()) << 24
                    | u64::from(crate::render::uses_rounded_outline(surface)) << 25
                    | u64::from(surface.material.force_opaque) << 26
                    | u64::from(surface.outline_color(false)[3]) << 27
                    | u64::from(surface.border_width() as u16) << 35,
            );
        }

        key.0
    }

    fn callbacks(&mut self, headless_hz: Option<u32>) {
        // arg1 is `callbacks-throttled`: callbacks held back this tick (hidden surfaces).
        let mut callbacks = stilra_trace::profile::span!("frame-callbacks");
        let mut throttled = 0_u64;
        let frame = crate::render::presentation::Frame::software(
            &mut self.clock.presentation_seq,
            headless_hz,
        );
        let now = (frame.ns / 1_000_000) as u32;
        let overview = self.render.anim.overview.visible();

        if headless_hz.is_some() {
            self.submit_feedback();
        }

        let hidden = self.occluded_ids();
        let cursor = self.pointer.cursor.surface();

        for s in &mut self.surfaces {
            frame.complete_on(s, &self.displays.wl, s.output, &mut self.trace);
            let pointer = cursor == Some(&s.obj);

            if s.callback_visible(&hidden, overview, pointer) {
                if s.frames.committed > 0 {
                    crate::profile::surfaces::callback_sent(s);
                }

                s.frames.completed = 0;
                s.frames.submitted = 0;

                for cb in s
                    .frames
                    .callbacks
                    .drain(..std::mem::take(&mut s.frames.committed))
                {
                    cb.done(now)
                }
            } else {
                let completed = std::mem::take(&mut s.frames.completed);

                if completed > 0 {
                    crate::profile::surfaces::callback_sent(s);
                    s.frames.submitted = s.frames.submitted.saturating_sub(completed);
                    s.frames.committed -= completed;

                    for cb in s.frames.callbacks.drain(..completed) {
                        cb.done(now);
                    }
                }

                throttled += s.frames.committed as u64;
            }
        }

        self.callbacks.occlusion.recycle(hidden);

        if let Some(span) = &mut callbacks {
            span.set_arg(1, throttled);
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;

#[cfg(feature = "unit-tests")]
mod cache_tests;

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn occlusion_key_tracks_force_opaque_and_outline_alpha() {
    let mut scene = crate::testing::scene::Scene::new(1);
    let idx = scene.surface(0, 4);
    scene.state.surfaces[idx].decoration.indicator.handle = false;
    scene.state.dirty.clear();

    let base = scene.state.occlusion_key();
    scene.state.surfaces[idx].material.force_opaque = true;
    let after_force = scene.state.occlusion_key();
    assert_ne!(base, after_force);

    scene.state.surfaces[idx].decoration.outline.inactive[3] ^= 1;
    let after_outline = scene.state.occlusion_key();
    assert_ne!(after_force, after_outline);
}
