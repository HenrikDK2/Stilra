use super::damage::FrameDamage;

use std::sync::atomic::{AtomicBool, Ordering};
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

use wm_core::layout::Rect;

const NANOS_PER_SECOND: u64 = 1_000_000_000;

/// The protocol object a frame is delivered through.
#[derive(Clone)]
pub(crate) enum FrameObject {
    Ext(ExtImageCopyCaptureFrameV1),
    Wlr(ZwlrScreencopyFrameV1),
}

impl FrameObject {
    pub(crate) fn is_alive(&self) -> bool {
        match self {
            Self::Ext(object) => object.is_alive(),
            Self::Wlr(object) => object.is_alive(),
        }
    }

    pub(crate) fn is_ext(&self, object: &ExtImageCopyCaptureFrameV1) -> bool {
        matches!(self, Self::Ext(held) if held == object)
    }

    pub(crate) fn is_wlr(&self, object: &ZwlrScreencopyFrameV1) -> bool {
        matches!(self, Self::Wlr(held) if held == object)
    }

    /// Send `failed` once; a frame gets exactly one `ready` or `failed`.
    pub(crate) fn fail(&self, reason: FailureReason) {
        match self {
            Self::Ext(object) => fail_frame(object, reason),
            Self::Wlr(object) => {
                if mark_finished(object) {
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
    pub(crate) fn ready(
        &self,
        damage: &FrameDamage,
        origin: Rect,
        report_damage: bool,
        composed_ns: u64,
    ) {
        let seconds = composed_ns / NANOS_PER_SECOND;
        let (high, low) = ((seconds >> 32) as u32, seconds as u32);
        let nanos = (composed_ns % NANOS_PER_SECOND) as u32;

        match self {
            Self::Ext(object) => {
                if !mark_finished(object) {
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
            Self::Wlr(object) => {
                if !mark_finished(object) {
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
pub(crate) struct Frame {
    pub(crate) object: FrameObject,
    pub(crate) buffer: Option<WlBuffer>,
    /// Client `damage_buffer` regions, copied in addition to compositor damage.
    pub(crate) damage: FrameDamage,
    /// Part of the output the frame shows, in output pixels.
    pub(crate) crop: Rect,
    /// Deliver only once the buffer has damage; otherwise the whole crop at once.
    pub(crate) wait_for_damage: bool,
    pub(crate) captured: bool,
    /// `capture-idle` already traced for this frame.
    pub(crate) idle_traced: bool,
}

impl Frame {
    pub(crate) fn new(object: FrameObject, crop: Rect) -> Self {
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
pub(crate) struct FrameData {
    pub(crate) session: u32,
    finished: AtomicBool,
    captured: AtomicBool,
}

impl FrameData {
    pub(crate) fn new(session: u32) -> Self {
        Self {
            session,
            finished: AtomicBool::new(false),
            captured: AtomicBool::new(false),
        }
    }

    /// Record a `capture` request; `true` if one was already sent.
    pub(crate) fn mark_captured(&self) -> bool {
        self.captured.swap(true, Ordering::Relaxed)
    }
}

/// Mark the frame finished; `false` if `ready` or `failed` was already sent.
fn mark_finished(frame: &impl Resource) -> bool {
    frame
        .data::<FrameData>()
        .is_some_and(|data| !data.finished.swap(true, Ordering::Relaxed))
}

/// Send `failed` once; a frame gets exactly one `ready` or `failed`.
pub(crate) fn fail_frame(frame: &ExtImageCopyCaptureFrameV1, reason: FailureReason) {
    if mark_finished(frame) {
        frame.failed(reason);
    }
}
