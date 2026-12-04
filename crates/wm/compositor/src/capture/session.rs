use super::{
    damage::FrameDamage,
    target::{Kind, Refused, Target},
};

use std::{
    os::fd::OwnedFd,
    sync::atomic::{AtomicBool, Ordering},
};

use wayland_protocols::ext::image_copy_capture::v1::server::{
    ext_image_copy_capture_frame_v1::{ExtImageCopyCaptureFrameV1, FailureReason},
    ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1,
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_core::layout::Rect;

/// Client buffers whose damage a session tracks; clients rotate two to four.
pub(crate) const SLOTS: usize = 4;

/// One client buffer known to a session, with damage since its last write.
pub(crate) struct Slot {
    pub(crate) buffer: WlBuffer,
    pub(crate) target: Target,
    pub(crate) damage: FrameDamage,
    /// Session frame sequence of the last write, for least-recently-used replacement.
    used: u64,
}

/// The session's single live `ext_image_copy_capture_frame_v1`.
pub(crate) struct Frame {
    pub(crate) object: ExtImageCopyCaptureFrameV1,
    pub(crate) buffer: Option<WlBuffer>,
    /// Client `damage_buffer` regions, copied in addition to compositor damage.
    pub(crate) damage: FrameDamage,
    pub(crate) captured: bool,
    /// `capture-idle` already traced for this frame.
    pub(crate) idle_traced: bool,
}

/// An output capture session over ext-image-copy-capture.
pub(crate) struct Session {
    pub(crate) id: u32,
    pub(crate) object: ExtImageCopyCaptureSessionV1,
    pub(crate) frame: Option<Frame>,
    pub(crate) slots: Vec<Slot>,
    /// Write fence of a busy dma-buf, watched on the main poll until it signals.
    pub(crate) fence: Option<OwnedFd>,
    /// Frames delivered so far.
    pub(crate) seq: u64,
    /// Buffer kind last reported by `capture-format`.
    pub(crate) format: Option<Kind>,
}

impl Session {
    pub(crate) fn new(id: u32, object: ExtImageCopyCaptureSessionV1) -> Self {
        Self {
            id,
            object,
            frame: None,
            slots: Vec::with_capacity(SLOTS),
            fence: None,
            seq: 0,
            format: None,
        }
    }

    /// Add composed damage to every tracked buffer.
    pub(crate) fn damage(&mut self, rect: Rect) {
        for slot in &mut self.slots {
            slot.damage.add(rect);
        }
    }

    /// Index of the slot for `buffer`, creating it with full damage on first use.
    pub(crate) fn slot(&mut self, buffer: &WlBuffer, bounds: Rect) -> Result<usize, Refused> {
        self.slots.retain(|slot| slot.buffer.is_alive());

        if let Some(index) = self.slots.iter().position(|slot| slot.buffer == *buffer) {
            return Ok(index);
        }

        let slot = Slot {
            buffer: buffer.clone(),
            target: Target::new(buffer, bounds.w, bounds.h)?,
            damage: FrameDamage::full(bounds),
            used: self.seq,
        };

        if self.slots.len() < SLOTS {
            self.slots.push(slot);
            return Ok(self.slots.len() - 1);
        }

        let oldest = (0..self.slots.len())
            .min_by_key(|index| self.slots[*index].used)
            .unwrap_or(0);
        self.slots[oldest] = slot;

        Ok(oldest)
    }

    pub(crate) fn mark_used(&mut self, index: usize) {
        self.slots[index].used = self.seq;
        self.slots[index].damage.clear();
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
pub(crate) fn mark_finished(frame: &ExtImageCopyCaptureFrameV1) -> bool {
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
