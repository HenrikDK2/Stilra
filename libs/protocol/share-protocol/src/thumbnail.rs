//! A damage-driven, shared-memory thumbnail from a bounded capture session.

use super::client::{
    wm_share_pool_v1::{self as pool, WmSharePoolV1},
    wm_share_session_v1::{self as session, Reason, WmShareSessionV1},
    wm_share_v1::Memory,
};

use crate::pixels::Pixels;
use stilra_sys::shared_mapping::SharedMapping;
use wayland_client::{Dispatch, QueueHandle};

mod slot;
use slot::{BPP, MAX_HEIGHT, MAX_WIDTH, Slot, crop_fits, crop_in_slot, validate_slot};

const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");

/// Retains the latest image and arms one capture at a time. Drop to stop capture.
///
/// The captured window draws its next frame once a capture read this one. After each new
/// image the host therefore calls [`Self::capture_next`] with its next painted frame, or
/// a hidden window would draw faster than any screen.
///
/// ```no_run
/// # use stilra_share_protocol::client::wm_share_session_v1::WmShareSessionV1;
/// # use stilra_share_protocol::thumbnail::Thumbnail;
/// # fn show(session: WmShareSessionV1) {
/// let thumbnail = Thumbnail::new(session);
/// let latest = thumbnail.image();
/// # }
/// ```
pub struct Thumbnail {
    session: WmShareSessionV1,
    pool: Option<WmSharePoolV1>,
    slots: [Option<Slot>; 2],
    /// The slot to capture into once the host has painted the latest image.
    next: Option<u32>,
    maximum: (u32, u32),
    pool_size: (u32, u32),
    xrgb: bool,
    private: bool,
    visible: bool,
    image: Pixels,
}

impl Thumbnail {
    pub fn new(session: WmShareSessionV1) -> Self {
        Self {
            session,
            pool: None,
            slots: [None, None],
            next: None,
            maximum: (0, 0),
            pool_size: (0, 0),
            xrgb: false,
            private: false,
            visible: false,
            image: Pixels {
                width: 0,
                height: 0,
                pixels: Vec::new(),
            },
        }
    }

    pub fn image(&self) -> Option<&Pixels> {
        (self.visible && self.image.width != 0).then_some(&self.image)
    }

    pub fn owns_session(&self, object: &WmShareSessionV1) -> bool {
        &self.session == object
    }

    pub fn owns_pool(&self, object: &WmSharePoolV1) -> bool {
        self.pool.as_ref() == Some(object)
    }

    /// Handle events on the session; returns whether the displayed image changed.
    pub fn session_event<D, Key>(
        &mut self,
        object: &WmShareSessionV1,
        event: session::Event,
        queue: &QueueHandle<D>,
        key: Key,
    ) -> bool
    where
        D: Dispatch<WmSharePoolV1, Key> + 'static,
        Key: Send + Sync + 'static,
    {
        if object != &self.session {
            return false;
        }

        match event {
            session::Event::Constraints {
                max_width,
                max_height,
                ..
            } => {
                self.maximum = (max_width, max_height);
                self.xrgb = false;
            }
            session::Event::Format { fourcc } if fourcc == XRGB8888 => self.xrgb = true,
            session::Event::Done { serial }
                if self.xrgb
                    && (1..=MAX_WIDTH).contains(&self.maximum.0)
                    && (1..=MAX_HEIGHT).contains(&self.maximum.1) =>
            {
                self.release_pool();
                self.pool_size = self.maximum;
                self.pool = Some(object.buffer_pool(
                    serial,
                    2,
                    XRGB8888,
                    Vec::new(),
                    Memory::Memfd as u32,
                    self.maximum.0,
                    self.maximum.1,
                    queue,
                    key,
                ));
            }

            session::Event::State { state } => {
                self.private = state.into_result().ok() != Some(session::State::Live);

                if self.private {
                    self.image.width = 0;
                    return std::mem::replace(&mut self.visible, false);
                }
            }
            session::Event::Stopped { .. } => return self.stopped(),
            _ => {}
        }

        false
    }

    fn release_pool(&mut self) {
        if let Some(pool) = self.pool.take() {
            pool.destroy();
        }

        self.slots = [None, None];
        self.next = None;
        self.pool_size = (0, 0);
    }

    fn stopped(&mut self) -> bool {
        // The panel may keep the card open after the session becomes inert.
        self.release_pool();
        self.image = Pixels::default();
        std::mem::replace(&mut self.visible, false)
    }

    /// The host painted the latest image: arm the capture of the one after it.
    pub fn capture_next(&mut self) {
        if let Some(slot) = self.next.take()
            && let Some(pool) = &self.pool
        {
            pool.capture(slot);
        }
    }

    /// Handle events on the pool; returns whether a new image can be painted. The next
    /// capture then waits for [`Self::capture_next`].
    pub fn pool_event(&mut self, object: &WmSharePoolV1, event: pool::Event) -> bool {
        if self.pool.as_ref() != Some(object) {
            return false;
        }

        match event {
            pool::Event::SlotMemfd {
                slot,
                fd,
                offset,
                stride,
                size,
            } => {
                let dims = if self.pool_size != (0, 0) {
                    self.pool_size
                } else {
                    self.maximum
                };
                if let Some(slot) = self.slots.get_mut(slot as usize) {
                    *slot = None;
                    if let Some((offset, stride, size)) = validate_slot(dims, offset, stride, size)
                        && let Ok(memory) = SharedMapping::read_only(fd, size)
                    {
                        *slot = Some(Slot {
                            memory,
                            offset,
                            stride,
                        });
                    }
                }
            }
            pool::Event::Done { .. } => object.capture(0),
            pool::Event::Ready {
                slot,
                crop_x,
                crop_y,
                crop_width,
                crop_height,
                ..
            } => {
                let result =
                    !self.private && self.read(slot, (crop_x, crop_y), (crop_width, crop_height));

                if result {
                    self.next = Some(slot);
                } else {
                    object.capture(slot);
                }

                return result;
            }
            _ => {}
        }

        false
    }

    fn read(&mut self, slot: u32, (x, y): (u32, u32), (width, height): (u32, u32)) -> bool {
        let Some(slot) = self.slots.get(slot as usize).and_then(Option::as_ref) else {
            return false;
        };

        if !crop_fits(self.maximum, (x, y), (width, height))
            || !crop_in_slot(slot, (x, y), (width, height))
        {
            return false;
        }

        let mut row = [0; MAX_WIDTH as usize * BPP];
        let row = &mut row[..width as usize * BPP];
        self.image.pixels.clear();

        // Reserve once for the frame. Preserve the growth thresholds of
        // appending rows, capped at the negotiated pool dimensions.
        let needed = (width * height) as usize;
        let capacity = self.image.pixels.capacity();

        if capacity < needed {
            let limit = self.maximum.0.min(MAX_WIDTH) * self.maximum.1.min(MAX_HEIGHT);
            let mut next = if capacity == 0 {
                width as usize
            } else {
                capacity
            };
            while next < needed {
                next = (next * 2).max(width as usize);
            }

            self.image.pixels.reserve_exact(next.min(limit as usize));
        }

        for line in y..y + height {
            let Some(offset) = (line as usize)
                .checked_mul(slot.stride)
                .and_then(|row_offset| slot.offset.checked_add(row_offset))
                .and_then(|row_offset| {
                    (x as usize)
                        .checked_mul(BPP)
                        .and_then(|col_offset| row_offset.checked_add(col_offset))
                })
            else {
                self.image.width = 0;
                return std::mem::replace(&mut self.visible, false);
            };

            if slot.memory.read(offset, row).is_err() {
                self.image.width = 0;
                return std::mem::replace(&mut self.visible, false);
            }

            self.image.pixels.extend(
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|bytes| u32::from_le_bytes(*bytes) | 0xff00_0000),
            );
        }

        self.image.width = width as usize;
        self.image.height = height as usize;
        self.visible = true;

        true
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        self.release_pool();
        self.session.stop(Reason::Client);
    }
}

#[cfg(test)]
mod tests;
