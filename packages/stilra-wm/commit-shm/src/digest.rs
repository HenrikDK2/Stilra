//! Only the opt-in callback verifier builds observations. Compare fields
//! directly and leave diagnostic formatting to a failed assertion.
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::layout::Rect;
use wm_state::Configure;
use wm_state::State;

#[derive(Debug, PartialEq, Eq)]
pub struct CommitDigest {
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
    scale: wm_output::scale::Scale,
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
pub trait FastDigestStateOps {
    fn commit_digest(&self, obj: &WlSurface, fast: bool) -> CommitDigest;
}

impl FastDigestStateOps for State {
    #[inline]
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
