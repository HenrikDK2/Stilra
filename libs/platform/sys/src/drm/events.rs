use super::{Card, field, invalid, word};
use std::io::{self, Read};

// drm/drm.h `DRM_EVENT_*` record types.
const DRM_EVENT_VBLANK: u32 = 0x01;
const DRM_EVENT_FLIP_COMPLETE: u32 = 0x02;

// Byte offsets in drm/drm.h struct drm_event (the header of every record).
const EVENT_TYPE: usize = 0;
const EVENT_LENGTH: usize = 4;
const EVENT_HEADER_SIZE: usize = 8;

// Byte offsets in drm/drm.h struct drm_event_vblank.
const VBLANK_USER_DATA: usize = 8;
const VBLANK_SECONDS: usize = 16;
const VBLANK_MICROSECONDS: usize = 20;
const VBLANK_SEQUENCE: usize = 24;
const VBLANK_CRTC: usize = 28;

impl Card {
    /// Read pending events into `buf`; the DRM fd is nonblocking.
    pub fn read_events<'a>(&self, buf: &'a mut [u8]) -> io::Result<Events<'a>> {
        let n = self.file.as_ref().read(buf)?;

        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "DRM device disconnected",
            ));
        }

        Ok(Events {
            remaining: &buf[..n],
        })
    }
}

/// Vblank and flip-complete events in a buffer read from a DRM fd.
///
/// Records of other types are skipped by their length. A header with a bad length
/// yields one error and ends the iteration; an event record too short for its fields
/// yields an error and iteration continues after it.
pub struct Events<'a> {
    /// Records not yet decoded.
    remaining: &'a [u8],
}

/// drm/drm.h, struct drm_event_vblank, for vblank and flip-complete records.
#[derive(Debug)]
pub struct FlipEvent {
    /// True for a page-flip completion, false for a vblank event.
    pub page_flip: bool,
    pub user_data: u64,
    pub seconds: u32,
    pub microseconds: u32,
    pub sequence: u32,
    pub crtc: u32,
}

impl Events<'_> {
    /// Decode the first record and advance past it.
    ///
    /// Returns `Ok(None)` for record types other than vblank and flip-complete. A header
    /// error leaves `remaining` empty, so iteration stops.
    fn next_record(&mut self) -> io::Result<Option<FlipEvent>> {
        let bytes = std::mem::take(&mut self.remaining);
        let kind = word(bytes, EVENT_TYPE)?;
        let length = word(bytes, EVENT_LENGTH)? as usize;

        if length < EVENT_HEADER_SIZE {
            return Err(invalid());
        }

        let (record, tail) = bytes.split_at_checked(length).ok_or_else(invalid)?;
        self.remaining = tail;

        if kind != DRM_EVENT_VBLANK && kind != DRM_EVENT_FLIP_COMPLETE {
            return Ok(None);
        }

        Ok(Some(FlipEvent {
            page_flip: kind == DRM_EVENT_FLIP_COMPLETE,
            user_data: u64::from_ne_bytes(field(record, VBLANK_USER_DATA)?),
            seconds: word(record, VBLANK_SECONDS)?,
            microseconds: word(record, VBLANK_MICROSECONDS)?,
            sequence: word(record, VBLANK_SEQUENCE)?,
            crtc: word(record, VBLANK_CRTC)?,
        }))
    }
}

impl Iterator for Events<'_> {
    type Item = io::Result<FlipEvent>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.remaining.is_empty() {
            if let Some(event) = self.next_record().transpose() {
                return Some(event);
            }
        }

        None
    }
}
