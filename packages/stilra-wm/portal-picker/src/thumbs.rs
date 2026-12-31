//! Live thumbnails: one `thumbnail_source` session per card, paced by the
//! host timer. wm downscales; this only maps slots and converts rows.
use super::{
    images::{Images, Subject},
    session::State,
};

use stilra_share_protocol::client::{
    wm_share_pool_v1::{self, WmSharePoolV1},
    wm_share_session_v1::{self, Reason, WmShareSessionV1},
    wm_share_source_v1::WmShareSourceV1,
    wm_share_v1::{CursorMode, Memory, SizeMode, WmShareV1},
};

use stilra_share_protocol::pixels::Pixels;

use crate::slot::SlotPixels;
use wayland_client::{Connection, Dispatch, QueueHandle};

pub const MAX_WIDTH: u32 = 320;
pub const MAX_HEIGHT: u32 = 200;
const SLOTS: u32 = 2;
/// Upper bound on one thumbnail memfd mapping (16x raw 320x200x4 = 256 KiB).
const MAX_SLOT_BYTES: usize = 4 * 1024 * 1024;

/// Thumbnail refresh interval: 3 frames per second.
pub const INTERVAL_MS: u64 = 333;

struct Entry {
    subject: Subject,
    session: WmShareSessionV1,
    pool: Option<WmSharePoolV1>,
    fourcc: Option<u32>,
    max: (u32, u32),
    slots: Vec<SlotPixels>,
    /// Pool ready and no capture pending.
    idle: bool,
    next_slot: usize,
}

impl Entry {
    fn destroy_pool(&mut self) {
        if let Some(pool) = self.pool.take() {
            pool.destroy();
        }
        self.slots.clear();
    }

    fn stop(mut self) {
        self.destroy_pool();
        self.session.stop(Reason::Client);
    }
}

#[derive(Default)]
pub struct Thumbs {
    entries: Vec<Entry>,
    pub images: Images,
    /// An image changed since the host last painted.
    pub dirty: bool,
}

impl Thumbs {
    pub fn active(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Starts sessions for new subjects and stops those no longer wanted.
    pub fn sync(&mut self, share: &WmShareV1, wanted: &[Subject], queue: &QueueHandle<State>) {
        let mut index = 0;

        // perf-ok: small fixed list (wanted is only the visible grid cells)
        while index < self.entries.len() {
            if wanted.contains(&self.entries[index].subject) {
                index += 1;
                continue;
            }

            let entry = self.entries.remove(index);

            self.images.forget(&entry.subject);
            entry.stop();
        }

        for subject in wanted {
            // perf-ok: small fixed list (entries mirror the visible grid cells)
            if !self.entries.iter().any(|entry| &entry.subject == subject) {
                let entry = Self::start(share, subject.clone(), queue);

                self.entries.push(entry);
            }
        }
    }

    fn start(share: &WmShareV1, subject: Subject, queue: &QueueHandle<State>) -> Entry {
        let source = match &subject {
            Subject::Window(handle) => share.toplevel_source(*handle, queue, ()),
            Subject::Output(name) => share.output_source(name.clone(), queue, ()),
        };

        let thumb = share.thumbnail_source(&source, MAX_WIDTH, MAX_HEIGHT, queue, ());
        let session = share.create_session(
            &thumb,
            CursorMode::Hidden,
            SizeMode::Fit,
            0,
            0,
            String::new(),
            String::new(),
            queue,
            subject.clone(),
        );

        source.destroy();
        thumb.destroy();

        Entry {
            subject,
            session,
            pool: None,
            fourcc: None,
            max: (MAX_WIDTH, MAX_HEIGHT),
            slots: Vec::new(),
            idle: false,
            next_slot: 0,
        }
    }

    /// Arms every idle entry once; called by the pacing timer.
    pub fn tick(&mut self) {
        for entry in &mut self.entries {
            if let (true, Some(pool)) = (entry.idle, &entry.pool) {
                pool.capture(entry.next_slot as u32);
                entry.idle = false;
            }
        }
    }

    pub fn stop_all(&mut self) {
        for entry in self.entries.drain(..) {
            entry.stop();
        }

        self.images = Images::default();
    }

    fn entry(&mut self, subject: &Subject) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| &entry.subject == subject)
    }
}

impl Dispatch<WmShareSessionV1, Subject> for State {
    fn event(
        state: &mut Self,
        session: &WmShareSessionV1,
        event: wm_share_session_v1::Event,
        subject: &Subject,
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let Some(entry) = state.thumbs.entry(subject) else {
            return;
        };

        match event {
            wm_share_session_v1::Event::Constraints {
                max_width,
                max_height,
                ..
            } => {
                entry.max = (max_width.max(1), max_height.max(1));
            }
            wm_share_session_v1::Event::Format { fourcc } if entry.fourcc.is_none() => {
                entry.fourcc = Some(fourcc);
            }
            wm_share_session_v1::Event::Done { serial } => {
                let Some(fourcc) = entry.fourcc else {
                    return;
                };

                entry.destroy_pool();
                let share_pool = session.buffer_pool(
                    serial,
                    SLOTS,
                    fourcc,
                    Vec::new(),
                    Memory::Memfd as u32,
                    entry.max.0,
                    entry.max.1,
                    queue,
                    subject.clone(),
                );

                entry.pool = Some(share_pool);
            }
            wm_share_session_v1::Event::Stopped { .. } => {
                entry.idle = false;
                entry.destroy_pool();
            }
            _ => {}
        }
    }
}

impl Dispatch<WmSharePoolV1, Subject> for State {
    fn event(
        state: &mut Self,
        pool: &WmSharePoolV1,
        event: wm_share_pool_v1::Event,
        subject: &Subject,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let thumbs = &mut state.thumbs;
        let Some(entry) = thumbs.entry(subject) else {
            return;
        };
        if entry.pool.as_ref() != Some(pool) {
            return;
        }

        match event {
            wm_share_pool_v1::Event::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => {
                if slot >= SLOTS || slot as usize != entry.slots.len() {
                    return;
                }

                let Ok(pixels) = SlotPixels::map(&fd, offset, stride, size, MAX_SLOT_BYTES)
                    .inspect_err(|error| {
                        stilra_log::warn!(
                            "portal-picker",
                            error = error,
                            "thumbnail slot unmapped"
                        );
                    })
                else {
                    return;
                };

                entry.slots.push(pixels);
            }
            wm_share_pool_v1::Event::Done { .. } => {
                // First frame at once; the pacing timer takes over after it.
                if let Some(pool) = &entry.pool {
                    pool.capture(entry.next_slot as u32);
                }
            }
            wm_share_pool_v1::Event::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                ..
            } => {
                let image = entry
                    .slots
                    .get(slot as usize)
                    .and_then(|pixels| pixels.read_crop(crop_x, crop_y, crop_width, crop_height));

                entry.idle = true;
                entry.next_slot = (slot as usize + 1) % SLOTS as usize;

                if let Some(image) = image {
                    let subject = entry.subject.clone();

                    thumbs.images.set(
                        subject,
                        Pixels {
                            width: image.width,
                            height: image.height,
                            pixels: image.pixels,
                        },
                    );
                    thumbs.dirty = true;
                }
            }
            wm_share_pool_v1::Event::CaptureFailed { .. } => entry.idle = true,
            _ => {}
        }
    }
}

impl Dispatch<WmShareSourceV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &WmShareSourceV1,
        _: <WmShareSourceV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
