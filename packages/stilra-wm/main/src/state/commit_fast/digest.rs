//! Only the opt-in callback verifier builds observations. Compare fields
//! directly and leave diagnostic formatting to a failed assertion.
use super::{State, WlSurface};
use wm_core::layout::Rect;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct CommitDigest {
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
    window_geometry: Option<(i32, i32, i32, i32)>,
    configured: Option<(i32, i32, bool, bool)>,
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

impl State {
    pub(super) fn commit_digest(&self, obj: &WlSurface, fast: bool) -> CommitDigest {
        let surfaces = self
            .surfaces
            .iter()
            .map(|s| SurfaceDigest {
                id: s.id,
                rect: s.rect,
                stack: s.stack,
                mapped: s.mapped,
                image: Image {
                    size: (s.image_w, s.image_h),
                    alpha: s.alpha,
                    lazy: s.lazy,
                    solid: s.solid_pixel,
                },
                geometry: s.geometry,
                window_geometry: s.window_geometry,
                configured: s.configured,
                scale: s.scale,
                min: s.limits.min,
                max: s.limits.max,
                has_buffer: s.has_committed_buffer,
                committed_callbacks: if fast && s.obj == *obj {
                    s.callbacks.len()
                } else {
                    s.committed_callbacks
                },
                callbacks: s.callbacks.len(),
                model: self.model.rect(s.id),
                queued: s.dma.queue_len(),
                copies: self.shm_copies.in_flight(s.id),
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

    #[stilra_unit::test]
    fn callback_prediction_matches_full_finish_and_observes_other_damage() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        let obj = state.surfaces[1].obj.clone();
        state.surfaces[1].committed_callbacks = 0;
        let expected = state.commit_digest(&obj, true);
        assert_ne!(expected, state.commit_digest(&obj, false));
        state.commit_callbacks(1);
        assert_eq!(expected, state.commit_digest(&obj, false));

        state.surfaces[1].committed_callbacks = 0;
        state.verify_callbacks_only(&obj, |state| state.apply_commit(1));
        state.surfaces[0].damage.add(Rect::new(0, 0, 2, 1));
        assert_ne!(expected, state.commit_digest(&obj, false));
    }
}
