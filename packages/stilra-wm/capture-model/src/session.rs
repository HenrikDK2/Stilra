use super::{
    damage::FrameDamage,
    frame::Frame,
    target::{Kind, Refused, Target},
};

use ext::ext_image_copy_capture_session_v1::ExtImageCopyCaptureSessionV1;
use std::{os::fd::OwnedFd, sync::Arc};
use wayland_protocols::ext::image_copy_capture::v1::server as ext;

use wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_capture::{client::ClientBuffer, content::Content};
use wm_core_api::layout::Rect;

/// Client buffers whose damage a session tracks; clients rotate two to four.
pub const SLOTS: usize = 4;

/// Capture worker writes since the target's pages were last discarded.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Residency {
    #[default]
    Empty,
    Rectangle(Rect),
    Mixed,
}

/// One client buffer known to a session, with damage since its last write.
pub struct Slot {
    pub buffer: WlBuffer,
    pub target: Arc<Target>,
    pub damage: FrameDamage,
    /// Part of the output this buffer holds, in output pixels.
    pub crop: Rect,
    /// Where the buffer last received the embedded cursor sprite.
    pub cursor: Option<super::cursor::Drawn>,
    /// Session frame sequence of the last write, for least-recently-used replacement.
    pub used: u64,
    pub resident: Residency,
    /// The buffer is XRGB2101010: it receives the output's PQ pixels, not the SDR frame.
    pub hdr: bool,
}

/// Shm formats a session offers for output frames.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Formats {
    /// XRGB8888 only.
    Sdr,
    /// XRGB8888, and XRGB2101010 carrying the output's PQ pixels.
    SdrAndHdr,
}

#[derive(PartialEq, Eq)]
enum Activity {
    Still,
    Sharing,
}

/// A capture session: an ext-image-copy-capture session (output or cursor
/// sprite), or the damage state a wlr-screencopy manager keeps across its frames.
pub struct Session {
    pub id: u32,
    pub content: Content,
    /// Absent for wlr-screencopy, which has no session object.
    pub object: Option<ExtImageCopyCaptureSessionV1>,
    pub frame: Option<Frame>,
    pub slots: Vec<Slot>,
    /// Write fence of a busy dma-buf, watched on the main poll until it signals.
    pub fence: Option<OwnedFd>,
    /// Frames delivered so far.
    pub seq: u64,
    /// Presentation time of the last frame.
    reported_ns: u64,
    /// A frame was requested after the first delivery, indicating ongoing capture.
    activity: Activity,
    /// Buffer kind and fourcc last reported by `capture-format`.
    pub format: Option<(Kind, [u8; 4])>,
    /// The owner is gone; the session ends with its pending frame.
    pub detached: bool,
    /// Toplevel source state; `None` for output sessions.
    pub window: Option<Box<crate::window::Window>>,
    /// Selected output and its pixel rectangle when the session was created.
    pub output: Option<(u32, Rect)>,
    /// Waiting for the portal to answer a consent dialog: no frames until released.
    pub held: bool,
    /// Copy running on the capture worker; frames wait until it finishes.
    pub copying: Option<InFlight>,
    /// Earliest time to release the compositor's mappings after a request waits for damage.
    pub release_at: Option<u64>,
    /// The last worker copy stopped early: the next runs to the end.
    pub protect: bool,
    /// The session advertises XRGB2101010 beside XRGB8888 (HDR output, readable pixels).
    pub formats: Formats,
}

impl Session {
    pub fn new(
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
    pub fn continue_sharing(&mut self) -> bool {
        if self.is_sharing() || self.seq == 0 || self.content == Content::Cursor {
            return false;
        }

        self.activity = Activity::Sharing;

        true
    }

    #[inline]
    pub fn is_sharing(&self) -> bool {
        self.activity == Activity::Sharing
    }

    /// Whether frames copy the composed output from `State.frame`.
    #[inline]
    pub fn reads_frame(&self) -> bool {
        self.content != Content::Cursor && self.window.is_none()
    }

    /// Its output kept its size and is at `canvas` now. The next frame of each buffer is a
    /// whole one, as its slot was made for the old place.
    pub fn move_output(&mut self, canvas: Rect) {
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
    pub fn frame_is(&self, object: &ZwlrScreencopyFrameV1) -> bool {
        self.frame
            .as_ref()
            .is_some_and(|frame| frame.object.is_wlr(object))
    }

    /// Add composed damage to every tracked buffer.
    #[inline]
    pub fn damage(&mut self, rect: Rect) {
        for slot in &mut self.slots {
            slot.damage.add(rect.clip(slot.crop));
        }
    }

    /// Damage every pixel of every tracked buffer.
    #[inline]
    pub fn damage_all(&mut self) {
        for slot in &mut self.slots {
            slot.damage = FrameDamage::full(slot.crop);
        }
    }

    /// Index of the slot for `buffer` showing `crop`, creating it with full damage
    /// on first use or when the crop changed.
    pub fn slot(&mut self, buffer: &WlBuffer, crop: Rect) -> Result<usize, Refused> {
        self.slots.retain(|slot| slot.buffer.is_alive());
        let held = self.slots.iter().position(|slot| slot.buffer == *buffer);

        if let Some(index) = held.filter(|index| self.slots[*index].crop == crop) {
            return Ok(index);
        }

        let slot = Slot {
            buffer: buffer.clone(),
            target: Arc::new(Target::new(
                ClientBuffer::of(buffer),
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
    pub fn check(&self, buffer: &WlBuffer, crop: Rect) -> Result<(), Refused> {
        Target::new(
            ClientBuffer::of(buffer),
            crop,
            self.content.fourcc(),
            self.formats == Formats::SdrAndHdr,
        )
        .map(drop)
    }

    /// Validate `buffer` constraints without mapping or retaining a slot, for a
    /// session still held awaiting consent.
    pub fn check_constraints(&self, buffer: &WlBuffer, crop: Rect) -> Result<(), Refused> {
        Target::check_constraints(
            ClientBuffer::of(buffer),
            crop,
            self.content.fourcc(),
            self.formats == Formats::SdrAndHdr,
        )
    }

    /// The time to report for a frame shown at `ns`: always later than the last one, as two
    /// frames can aim for one refresh and recorders refuse a frame that is not newer.
    #[inline]
    pub fn report_time(&mut self, ns: u64) -> u64 {
        self.reported_ns = ns.max(self.reported_ns + 1);
        self.reported_ns
    }

    #[inline]
    pub fn mark_used(&mut self, index: usize) {
        self.slots[index].used = self.seq;
        self.slots[index].damage.clear();
    }
}

/// A worker copy into one slot, and what its frame reports once it lands.
pub struct InFlight {
    /// The frame object this copy was submitted for; a replacement frame must not receive it.
    pub frame: Option<wm_capture::frame::FrameObject>,
    /// The lock began while the copy was pending; retry without publishing it.
    pub masked: bool,
    pub index: usize,
    /// Rectangles the copy writes; they return to the slot if it stops early.
    pub damage: FrameDamage,
    /// Where the copy draws the cursor sprite, in buffer crop terms.
    pub cursor: Option<super::cursor::Drawn>,
    /// The presentation time to report.
    pub shown_ns: u64,
    /// Main-thread time spent submitting the copy.
    pub submit_ns: u64,
}

impl Session {
    /// The pending frame's buffer asks for HDR pixels.
    #[inline]
    pub fn wants_hdr(&self) -> bool {
        self.formats == Formats::SdrAndHdr
            && self
                .frame
                .as_ref()
                .and_then(|frame| frame.buffer.as_ref())
                .and_then(|buffer| buffer.data::<wm_buffer::shm::Buffer>())
                .is_some_and(|shm| shm.ten_bit)
    }
}
