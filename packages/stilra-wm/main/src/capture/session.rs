use super::{
    damage::FrameDamage,
    frame::Frame,
    target::{ARGB8888, Kind, Refused, Target, XRGB8888},
};

use ext::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1;
use std::{os::fd::OwnedFd, sync::Arc};
use wayland_protocols::ext::image_copy_capture::v1::server as ext;

use wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_core::layout::Rect;

/// Client buffers whose damage a session tracks; clients rotate two to four.
pub(crate) const SLOTS: usize = 4;

/// Capture worker writes since the target's pages were last discarded.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Residency {
    #[default]
    Empty,
    Rectangle(Rect),
    Mixed,
}

/// One client buffer known to a session, with damage since its last write.
pub(crate) struct Slot {
    pub(crate) buffer: WlBuffer,
    pub(crate) target: Arc<Target>,
    pub(crate) damage: FrameDamage,
    /// Part of the output this buffer holds, in output pixels.
    pub(crate) crop: Rect,
    /// Where the buffer last received the embedded cursor sprite.
    pub(crate) cursor: Option<super::cursor::Drawn>,
    /// Session frame sequence of the last write, for least-recently-used replacement.
    pub(crate) used: u64,
    pub(super) resident: Residency,
    /// The buffer is XRGB2101010: it receives the output's PQ pixels, not the SDR frame.
    pub(crate) hdr: bool,
}

/// Shm formats a session offers for output frames.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Formats {
    /// XRGB8888 only.
    Sdr,
    /// XRGB8888, and XRGB2101010 carrying the output's PQ pixels.
    SdrAndHdr,
}

/// What a session's frames show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    /// An image source: the composed output, or a toplevel when `Session.window`
    /// is set. `cursor` embeds the pointer sprite (`paint_cursors`, `overlay_cursor`).
    Output { cursor: bool },
    /// The pointer sprite, for the capture session of a cursor session.
    Cursor,
}

impl Content {
    /// DRM fourcc of the session's buffers.
    pub(crate) fn fourcc(self) -> [u8; 4] {
        match self {
            Self::Output { .. } => XRGB8888,
            Self::Cursor => ARGB8888,
        }
    }

    /// The image a buffer holds: the output at `output`, or the cursor image (`sprite` size).
    pub(crate) fn area(self, output: Rect, sprite: (i32, i32)) -> Rect {
        match self {
            Self::Output { .. } => output,
            Self::Cursor => Rect::new(0, 0, sprite.0, sprite.1),
        }
    }
}

#[derive(PartialEq, Eq)]
enum Activity {
    Still,
    Sharing,
}

/// A capture session: an ext-image-copy-capture session (output or cursor
/// sprite), or the damage state a wlr-screencopy manager keeps across its frames.
pub(crate) struct Session {
    pub(crate) id: u32,
    pub(crate) content: Content,
    /// Absent for wlr-screencopy, which has no session object.
    pub(crate) object: Option<ExtImageCopyCaptureSessionV1>,
    pub(crate) frame: Option<Frame>,
    pub(crate) slots: Vec<Slot>,
    /// Write fence of a busy dma-buf, watched on the main poll until it signals.
    pub(crate) fence: Option<OwnedFd>,
    /// Frames delivered so far.
    pub(crate) seq: u64,
    /// Presentation time of the last frame.
    reported_ns: u64,
    /// A frame was requested after the first delivery, indicating ongoing capture.
    activity: Activity,
    /// Buffer kind and fourcc last reported by `capture-format`.
    pub(crate) format: Option<(Kind, [u8; 4])>,
    /// The owner is gone; the session ends with its pending frame.
    pub(crate) detached: bool,
    /// Toplevel source state; `None` for output sessions.
    pub(crate) window: Option<Box<super::window::Window>>,
    /// Selected output and its pixel rectangle when the session was created.
    pub(crate) output: Option<(u32, Rect)>,
    /// Waiting for the portal to answer a consent dialog: no frames until released.
    pub(crate) held: bool,
    /// Copy running on the capture worker; frames wait until it finishes.
    pub(crate) copying: Option<InFlight>,
    /// Earliest time to release the compositor's mappings after a request waits for damage.
    pub(crate) release_at: Option<u64>,
    /// The last worker copy stopped early: the next runs to the end.
    pub(crate) protect: bool,
    /// The session advertises XRGB2101010 beside XRGB8888 (HDR output, readable pixels).
    pub(crate) formats: Formats,
}

impl Session {
    pub(crate) fn new(
        id: u32,
        object: Option<ExtImageCopyCaptureSessionV1>,
        content: Content,
    ) -> Self {
        Self {
            id,
            content,
            object,
            frame: None,
            slots: Vec::with_capacity(SLOTS),
            fence: None,
            seq: 0,
            reported_ns: 0,
            activity: Activity::Still,
            format: None,
            detached: false,
            window: None,
            output: None,
            held: false,
            copying: None,
            release_at: None,
            protect: false,
            formats: Formats::Sdr,
        }
    }

    /// Report the transition from a still to continued capture once per session.
    pub(crate) fn continue_sharing(&mut self) -> bool {
        if self.is_sharing() || self.seq == 0 || self.content == Content::Cursor {
            return false;
        }

        self.activity = Activity::Sharing;

        true
    }

    pub(crate) fn is_sharing(&self) -> bool {
        self.activity == Activity::Sharing
    }

    /// Whether frames copy the composed output from `State.frame`.
    pub(crate) fn reads_frame(&self) -> bool {
        self.content != Content::Cursor && self.window.is_none()
    }

    /// Its output kept its size and is at `canvas` now. The next frame of each buffer is a
    /// whole one, as its slot was made for the old place.
    pub(super) fn move_output(&mut self, canvas: Rect) {
        let Some((_, place)) = &mut self.output else {
            return;
        };
        let (x, y) = (canvas.x - place.x, canvas.y - place.y);
        *place = canvas;

        if self.content != Content::Cursor
            && let Some(frame) = &mut self.frame
        {
            frame.crop.x += x;
            frame.crop.y += y;
        }
    }

    /// Whether `object` is this session's pending wlr-screencopy frame.
    pub(crate) fn frame_is(&self, object: &ZwlrScreencopyFrameV1) -> bool {
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.object.is_wlr(object))
    }

    /// Add composed damage to every tracked buffer.
    pub(crate) fn damage(&mut self, rect: Rect) {
        for slot in &mut self.slots {
            slot.damage.add(rect.clip(slot.crop));
        }
    }

    /// Damage every pixel of every tracked buffer.
    pub(crate) fn damage_all(&mut self) {
        for slot in &mut self.slots {
            slot.damage = FrameDamage::full(slot.crop);
        }
    }

    /// Index of the slot for `buffer` showing `crop`, creating it with full damage
    /// on first use or when the crop changed.
    pub(crate) fn slot(&mut self, buffer: &WlBuffer, crop: Rect) -> Result<usize, Refused> {
        self.slots.retain(|slot| slot.buffer.is_alive());
        let held = self.slots.iter().position(|slot| slot.buffer == *buffer);

        if let Some(index) = held.filter(|index| self.slots[*index].crop == crop) {
            return Ok(index);
        }

        let slot = Slot {
            buffer: buffer.clone(),
            target: Arc::new(super::target::target(
                buffer,
                crop,
                self.content.fourcc(),
                self.formats == Formats::SdrAndHdr,
            )?),
            damage: FrameDamage::full(crop),
            crop,
            cursor: None,
            used: self.seq,
            resident: Residency::Empty,
            hdr: buffer
                .data::<wm_buffer::shm::Buffer>()
                .is_some_and(|shm| shm.ten_bit),
        };

        if let Some(index) = held {
            self.slots[index] = slot;
            return Ok(index);
        }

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

    /// Validate `buffer` against `crop` without touching the slots, for a request that
    /// arrives while a worker copy holds slot indices.
    pub(crate) fn check(&self, buffer: &WlBuffer, crop: Rect) -> Result<(), Refused> {
        super::target::target(
            buffer,
            crop,
            self.content.fourcc(),
            self.formats == Formats::SdrAndHdr,
        )
        .map(drop)
    }

    /// Validate `buffer` constraints without mapping or retaining a slot, for a
    /// session still held awaiting consent.
    pub(crate) fn check_constraints(&self, buffer: &WlBuffer, crop: Rect) -> Result<(), Refused> {
        super::target::check_constraints(
            buffer,
            crop,
            self.content.fourcc(),
            self.formats == Formats::SdrAndHdr,
        )
    }

    /// The time to report for a frame shown at `ns`: always later than the last one, as two
    /// frames can aim for one refresh and recorders refuse a frame that is not newer.
    pub(super) fn report_time(&mut self, ns: u64) -> u64 {
        self.reported_ns = ns.max(self.reported_ns + 1);
        self.reported_ns
    }

    pub(crate) fn mark_used(&mut self, index: usize) {
        self.slots[index].used = self.seq;
        self.slots[index].damage.clear();
    }
}

/// A worker copy into one slot, and what its frame reports once it lands.
pub(crate) struct InFlight {
    /// The frame object this copy was submitted for; a replacement frame must not receive it.
    pub(crate) frame: Option<super::FrameObject>,
    /// The lock began while the copy was pending; retry without publishing it.
    pub(crate) masked: bool,
    pub(crate) index: usize,
    /// Rectangles the copy writes; they return to the slot if it stops early.
    pub(crate) damage: FrameDamage,
    /// Where the copy draws the cursor sprite, in buffer crop terms.
    pub(crate) cursor: Option<super::cursor::Drawn>,
    /// The presentation time to report.
    pub(crate) shown_ns: u64,
    /// Main-thread time spent submitting the copy.
    pub(crate) submit_ns: u64,
}
