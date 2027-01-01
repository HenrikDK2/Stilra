//! Only the opt-in callback verifier builds observations. Compare fields
//! directly and leave diagnostic formatting to a failed assertion.
use super::{State, WlSurface};
use crate::state::Configure;
use wm_core::layout::Rect;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CommitDigest {
    dirty: Vec<Rect>,
    windows_changed: bool,
    surfaces: Vec<SurfaceDigest>,
}

#[derive(Debug, PartialEq, Eq)]
struct Image {
    size: (i32, i32),
    alpha: bool,
    lazy: bool,
    solid: Option<[u8; 4]>,
}

#[derive(Debug, PartialEq, Eq)]
struct SurfaceDigest {
    id: u32,
    rect: Option<Rect>,
    stack: i8,
    mapped: bool,
    image: Image,
    geometry: Option<Rect>,
    window_geometry: Option<Rect>,
    configured: Option<Configure>,
    scale: crate::scale::Scale,
    min: (i32, i32),
    max: (i32, i32),
    has_buffer: bool,
    committed_callbacks: usize,
    callbacks: usize,
    model: Option<Rect>,
    queued: usize,
    copies: usize,
    damage: Vec<Rect>,
}

/// `State` operations of this module.
pub(crate) trait FastDigestStateOps {
    fn commit_digest(&self, obj: &WlSurface, fast: bool) -> CommitDigest;
}

impl FastDigestStateOps for State {
    fn commit_digest(&self, obj: &WlSurface, fast: bool) -> CommitDigest {
        let surfaces = self
            .surfaces
            .iter()
            .map(|s| SurfaceDigest {
                id: s.id,
                rect: s.rect,
                stack: s.order.layer,
                mapped: s.mapped,
                image: Image {
                    size: (s.image.w, s.image.h),
                    alpha: s.image.alpha,
                    lazy: s.image.upload.lazy,
                    solid: s.image.solid_pixel,
                },
                geometry: s.content.pixels,
                window_geometry: s.content.committed,
                configured: s.configures.sent,
                scale: s.scale,
                min: s.window.limits.min,
                max: s.window.limits.max,
                has_buffer: s.image.committed,
                committed_callbacks: if fast && s.obj == *obj {
                    s.frames.callbacks.len()
                } else {
                    s.frames.committed
                },
                callbacks: s.frames.callbacks.len(),
                model: self.model.rect(s.id),
                queued: s.dma.queue_len(),
                copies: self.shm.copies.in_flight(s.id),
                damage: s.damage.iter().collect(),
            })
            .collect();

        CommitDigest {
            dirty: self.dirty.iter().collect(),
            windows_changed: self.x.windows_changed,
            surfaces,
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::commit::apply::ApplyStateOps as _;
    use crate::commit::fast::FastStateOps as _;

    #[stilra_unit::test]
    fn callback_prediction_matches_full_finish_and_observes_other_damage() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let obj = state.surfaces[1].obj.clone();
        state.surfaces[1].frames.committed = 0;
        let expected = state.commit_digest(&obj, true);
        assert_ne!(expected, state.commit_digest(&obj, false));
        state.commit_callbacks(1);
        assert_eq!(expected, state.commit_digest(&obj, false));

        state.surfaces[1].frames.committed = 0;
        state.verify_callbacks_only(&obj, |state| state.apply_commit(1));
        state.surfaces[0].damage.add(Rect::new(0, 0, 2, 1));
        assert_ne!(expected, state.commit_digest(&obj, false));
    }
}
