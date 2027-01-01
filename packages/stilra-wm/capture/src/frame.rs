use crate::damage::FrameDamage;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::{
    ExtImageCopyCaptureFrameV1, FailureReason,
};

use wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::{
    Flags, ZwlrScreencopyFrameV1,
};

use wayland_server::{
    Resource,
    protocol::{wl_buffer::WlBuffer, wl_output::Transform},
};

use wm_core_api::layout::Rect;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// The protocol object a frame is delivered through.
#[derive(Clone)]
pub enum FrameObject {
    Ext(ExtImageCopyCaptureFrameV1, FrameData),
    Wlr(ZwlrScreencopyFrameV1, FrameData),
}

/// The protocol object identifies the frame.
impl PartialEq for FrameObject {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ext(first, _), Self::Ext(second, _)) => first == second,
            (Self::Wlr(first, _), Self::Wlr(second, _)) => first == second,
            _ => false,
        }
    }
}

impl Eq for FrameObject {}

impl FrameObject {
    pub fn is_alive(&self) -> bool {
        match self {
            Self::Ext(object, _) => object.is_alive(),
            Self::Wlr(object, _) => object.is_alive(),
        }
    }

    pub fn is_ext(&self, object: &ExtImageCopyCaptureFrameV1) -> bool {
        matches!(self, Self::Ext(held, _) if held == object)
    }

    pub fn is_wlr(&self, object: &ZwlrScreencopyFrameV1) -> bool {
        matches!(self, Self::Wlr(held, _) if held == object)
    }

    /// Send `failed` once; a frame gets exactly one `ready` or `failed`.
    pub fn fail(&self, reason: FailureReason) {
        match self {
            Self::Ext(object, data) => fail_frame(object, data, reason),
            Self::Wlr(object, data) => {
                if data.mark_finished() {
                    object.failed();
                }
            }
        }
    }

    /// Report `damage` (output coordinates, shifted by `origin` into buffer
    /// coordinates) and `ready`.
    ///
    /// A wlr frame gets damage only when `report_damage` is set, as for
    /// `copy_with_damage`.
    pub fn ready(&self, damage: &FrameDamage, origin: Rect, report_damage: bool, composed_ns: u64) {
        let seconds = composed_ns / NANOS_PER_SECOND;
        let (high, low) = ((seconds >> 32) as u32, seconds as u32);
        let nanos = (composed_ns % NANOS_PER_SECOND) as u32;

        match self {
            Self::Ext(object, data) => {
                if !data.mark_finished() {
                    return;
                }

                // Output captures read the upright canvas. The output's native
                // transform is advertised separately in wl_output.geometry.
                object.transform(Transform::Normal);

                for rect in damage.rects() {
                    object.damage(rect.x - origin.x, rect.y - origin.y, rect.w, rect.h);
                }

                object.presentation_time(high, low, nanos);
                object.ready();
            }
            Self::Wlr(object, data) => {
                if !data.mark_finished() {
                    return;
                }

                object.flags(Flags::empty());

                for rect in damage.rects().iter().filter(|_| report_damage) {
                    object.damage(
                        (rect.x - origin.x) as u32,
                        (rect.y - origin.y) as u32,
                        rect.w as u32,
                        rect.h as u32,
                    );
                }

                object.ready(high, low, nanos);
            }
        }
    }
}

/// A session's single live frame.
pub struct Frame {
    pub object: FrameObject,
    pub buffer: Option<WlBuffer>,
    /// Client `damage_buffer` regions, copied in addition to compositor damage.
    pub damage: FrameDamage,
    /// Part of the output the frame shows, in output pixels.
    pub crop: Rect,
    /// Deliver only once the buffer has damage; otherwise the whole crop at once.
    pub wait_for_damage: bool,
    pub captured: bool,
    /// `capture-idle` already traced for this frame.
    pub idle_traced: bool,
}

impl Frame {
    pub fn new(object: FrameObject, crop: Rect) -> Self {
        Self {
            object,
            buffer: None,
            damage: FrameDamage::default(),
            crop,
            wait_for_damage: true,
            captured: false,
            idle_traced: false,
        }
    }
}

/// User data of a frame object: its session and whether `ready` or `failed` was sent.
/// Clones share the flags: the frame a session holds and the object's user data.
#[derive(Clone)]
pub struct FrameData {
    pub session: u32,
    finished: Arc<AtomicBool>,
    captured: Arc<AtomicBool>,
}

impl FrameData {
    pub fn new(session: u32) -> Self {
        Self {
            session,
            finished: Arc::default(),
            captured: Arc::default(),
        }
    }

    /// Record a `capture` request; `true` if one was already sent.
    pub fn mark_captured(&self) -> bool {
        self.captured.swap(true, Ordering::Relaxed)
    }

    /// Mark the frame finished; `false` if `ready` or `failed` was already sent.
    fn mark_finished(&self) -> bool {
        !self.finished.swap(true, Ordering::Relaxed)
    }
}

/// Send `failed` once; a frame gets exactly one `ready` or `failed`.
pub fn fail_frame(frame: &ExtImageCopyCaptureFrameV1, data: &FrameData, reason: FailureReason) {
    if data.mark_finished() {
        frame.failed(reason);
    }
}
