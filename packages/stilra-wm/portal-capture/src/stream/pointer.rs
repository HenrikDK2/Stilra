//! Metadata cursor of a stream: the pointer wm reports, and the cursor-only
//! buffers that carry it when no video frame is due.
//!
//! The bitmap goes into a frame when the sprite changed or reappeared (and again until
//! a frame carrying it was published); positions ride every frame. A position
//! change with static video takes a free slot, writes a buffer with no pixels
//! (chunk size 0) and publishes it, paced to the stream's rate cap.
use super::session::{Buffers, Stream};

use stilra_pipewire::link::{CursorFrame, FrameMeta};
use wm_portal_core::capture::CaptureEvent;

use std::{fs::File, os::fd::OwnedFd, os::unix::fs::FileExt};
use stilra_pipewire::meta::Region;

const NSEC_PER_SEC: u64 = 1_000_000_000;

/// Largest cursor side the protocol allows.
const MAX_SPRITE_SIDE: u32 = 256;

/// The pixels of a `cursor_image` memfd; `None` for a size outside the protocol or a short file.
pub(super) fn read_sprite(fd: OwnedFd, width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > MAX_SPRITE_SIDE || height > MAX_SPRITE_SIDE {
        return None;
    }

    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // The fd still has the compositor's write offset.
    File::from(fd).read_exact_at(&mut pixels, 0).ok()?;

    Some(pixels)
}

/// A cursor sprite as wm sent it: ARGB8888 premultiplied rows.
pub(super) struct Sprite {
    pub serial: u32,
    pub width: u32,
    pub height: u32,
    pub hotspot: (i32, i32),
    pub pixels: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Pointer {
    /// The stream negotiated the cursor meta.
    pub enabled: bool,
    sprite: Option<Sprite>,
    position: (i32, i32),
    /// Sprite serial wm last reported the pointer with; 0: hidden.
    shown: u32,
    /// The consumer may not have the sprite yet.
    bitmap_pending: bool,
    /// Slot whose buffer carries the sprite, until it is published.
    bitmap_slot: Option<u32>,
    /// The position changed after the last frame that carried it.
    dirty: bool,
    /// Slot holding a cursor-only buffer.
    only_slot: Option<u32>,
    /// Content rectangle of the last frame; no cursor-only buffer before one exists.
    crop: Option<Region>,
    /// `ready` seq of the last video frame.
    seq: u32,
    last_ns: u64,
    /// Shortest gap between cursor-only buffers: the stream's rate cap.
    pub interval_ns: u64,
}

impl Pointer {
    pub fn set_sprite(&mut self, sprite: Sprite) {
        self.sprite = Some(sprite);
        self.bitmap_slot = None;
        self.bitmap_pending = true;
    }

    /// wm reported the pointer; `serial` 0 hides it.
    pub fn moved(&mut self, x: i32, y: i32, serial: u32) {
        if self.shown != serial {
            self.bitmap_pending = self.sprite.is_some();
            self.bitmap_slot = None;
        }
        self.shown = serial;
        self.position = (x, y);
        self.dirty = true;
    }

    /// A failed write leaves the bitmap pending for the next video or pointer update.
    fn write(&mut self, slot: u32, write: impl FnOnce(&CursorFrame<'_>) -> bool) {
        self.dirty = false;
        self.bitmap_slot = None;
        if let Some(frame) = self.frame()
            && write(&frame)
            && frame.bitmap.is_some()
        {
            self.bitmap_slot = Some(slot);
        }
    }

    fn frame(&self) -> Option<CursorFrame<'_>> {
        let sprite = self.sprite.as_ref()?;
        let visible = self.shown != 0 && self.shown == sprite.serial;
        let carries = visible && self.bitmap_pending;

        Some(CursorFrame {
            id: sprite.serial,
            position: self.position,
            hotspot: sprite.hotspot,
            visible,
            bitmap: carries.then_some((sprite.width, sprite.height, &sprite.pixels[..])),
        })
    }

    /// Slot `slot` went to the graph; true when it held a cursor-only buffer.
    pub fn published(&mut self, slot: u32) -> bool {
        if self.bitmap_slot == Some(slot) {
            self.bitmap_slot = None;
            self.bitmap_pending = false;
        }

        self.only_slot.take_if(|only| *only == slot).is_some()
    }

    /// New graph buffers or a refresh: the consumer needs the sprite again.
    pub fn resend_sprite(&mut self) {
        self.bitmap_pending = self.sprite.is_some();
        self.bitmap_slot = None;
        self.only_slot = None;
    }

    /// A video frame took over the queued slot.
    pub fn video_frame(&mut self, crop: Region, seq: u32) {
        self.crop = Some(crop);
        self.seq = seq;
        self.only_slot = None;
    }

    /// Cursor-only buffer allowed now: changed, and past the rate cap.
    fn due(&self, now_ns: u64) -> bool {
        self.enabled && self.dirty && self.crop.is_some() && now_ns >= self.next_ns()
    }

    fn next_ns(&self) -> u64 {
        self.last_ns.saturating_add(self.interval_ns)
    }

    /// When a throttled change goes out.
    pub fn deadline(&self) -> Option<u64> {
        (self.enabled && self.dirty && self.crop.is_some()).then(|| self.next_ns())
    }
}

impl Stream {
    /// Writes the pointer into the buffer of `slot`.
    pub(super) fn write_pointer(&mut self, slot: u32) {
        let Some(node) = &mut self.node else {
            return;
        };

        self.pointer
            .write(slot, |frame| node.write_cursor(slot, frame).is_ok());
    }

    /// The pointer changed: ride the queued frame, or publish a cursor-only buffer.
    pub(super) fn pointer_moved(&mut self, now_ns: u64) {
        let live = self.running && self.buffers == Buffers::Ready;

        if !live || !self.pointer.due(now_ns) {
            return;
        }

        let Some(crop) = self.pointer.crop else {
            return;
        };

        let slot = match self.slots.queued() {
            Some(slot) => slot,
            None => {
                // No free buffer: the next frame carries it; retry one gap on.
                let Some(slot) = self.slots.queue_cursor() else {
                    self.pointer.last_ns = now_ns;
                    return;
                };

                self.pointer.only_slot = Some(slot);
                self.write_pointer_only(slot, crop, now_ns);
                slot
            }
        };

        self.write_pointer(slot);
        self.pointer.last_ns = now_ns;
        self.publish(now_ns);
    }

    /// Header, crop and an empty chunk: a buffer that only carries the cursor meta.
    fn write_pointer_only(&mut self, slot: u32, crop: Region, now_ns: u64) {
        let Some(node) = &mut self.node else {
            return;
        };

        let frame = FrameMeta {
            pts_ns: now_ns,
            seq: u64::from(self.pointer.seq),
            corrupted: false,
            crop,
            damage: &[],
            chunk_offset: 0,
            chunk_size: 0,
            stride: 0,
        };

        if node.write_frame(slot, &frame).is_err() {
            self.slots.release_queued(slot);
            self.pointer.only_slot = None;
        }
    }

    /// wm's `cursor_image` or `cursor`: keep the state, send what changed.
    pub(super) fn cursor_event(&mut self, event: CaptureEvent, now_ns: u64) {
        if !self.pointer.enabled {
            return;
        }

        match event {
            CaptureEvent::CursorImage {
                fd,
                width,
                height,
                hotspot_x,
                hotspot_y,
                serial,
            } => {
                if let Some(pixels) = read_sprite(fd, width, height) {
                    self.pointer.set_sprite(Sprite {
                        serial,
                        width,
                        height,
                        hotspot: (hotspot_x, hotspot_y),
                        pixels,
                    });
                }
            }
            CaptureEvent::Cursor { x, y, serial } => {
                self.pointer.moved(x, y, serial);
                self.pointer_moved(now_ns);
            }
            _ => {}
        }
    }

    /// Sets the cursor-only gap from the rate cap, in fps.
    pub(super) fn set_pointer_cap(&mut self, cap_fps: u32) {
        self.pointer.interval_ns = NSEC_PER_SEC / u64::from(cap_fps.max(1));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn sprite(serial: u32) -> Sprite {
        Sprite {
            serial,
            width: 1,
            height: 1,
            hotspot: (0, 0),
            pixels: vec![255; 4],
        }
    }

    #[test]
    fn reentering_with_unchanged_serial_restores_bitmap() {
        let mut pointer = Pointer::default();
        pointer.set_sprite(sprite(1));
        pointer.moved(0, 0, 1);
        pointer.write(1, |frame| frame.bitmap.is_some());
        pointer.published(1);
        assert!(pointer.frame().unwrap().bitmap.is_none());
        pointer.moved(0, 0, 0);
        pointer.write(1, |frame| !frame.visible);
        pointer.published(1);
        pointer.moved(0, 0, 1);
        assert!(pointer.frame().unwrap().bitmap.is_some());
    }

    #[test]
    fn failed_write_cannot_acknowledge_a_pending_bitmap() {
        let mut pointer = Pointer::default();
        pointer.set_sprite(sprite(1));
        pointer.moved(0, 0, 1);
        pointer.write(1, |_| false);
        pointer.published(1);
        assert!(pointer.frame().unwrap().bitmap.is_some());
    }

    #[test]
    fn old_queued_slot_cannot_acknowledge_a_new_sprite() {
        let mut pointer = Pointer::default();
        pointer.set_sprite(sprite(1));
        pointer.moved(0, 0, 1);
        pointer.write(1, |_| true);
        pointer.set_sprite(sprite(2));
        pointer.moved(0, 0, 2);
        pointer.published(1);
        assert!(pointer.frame().unwrap().bitmap.is_some());
    }
}
