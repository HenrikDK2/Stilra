//! A damage-driven, shared-memory thumbnail from a bounded capture session.

use super::client::{
    wm_share_pool_v1::{self as pool, WmSharePoolV1},
    wm_share_session_v1::{self as session, Reason, WmShareSessionV1},
    wm_share_v1::Memory,
};

use crate::pixels::Pixels;
use stilra_sys::shared_mapping::SharedMapping;
use wayland_client::{Dispatch, QueueHandle};

const XRGB8888: u32 = u32::from_le_bytes(*b"XR24");
const MAX_WIDTH: u32 = 320;
const MAX_HEIGHT: u32 = 200;

struct Slot {
    memory: SharedMapping,
    offset: usize,
    stride: usize,
}

/// Retains the latest image and arms one capture at a time. Drop to stop capture.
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
    maximum: (u32, u32),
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
            maximum: (0, 0),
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
    }

    fn stopped(&mut self) -> bool {
        // The panel may keep the card open after the session becomes inert.
        self.release_pool();
        self.image = Pixels::default();
        std::mem::replace(&mut self.visible, false)
    }

    /// Handle events on the pool; returns whether a new image can be painted.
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
                if let Some(slot) = self.slots.get_mut(slot as usize)
                    && let Ok(memory) = SharedMapping::read_only(fd, size as usize)
                {
                    *slot = Some(Slot {
                        memory,
                        offset: offset as usize,
                        stride: stride as usize,
                    });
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
                object.capture(slot);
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

        if !crop_fits(self.maximum, (x, y), (width, height)) {
            return false;
        }

        let mut row = [0; MAX_WIDTH as usize * 4];
        let row = &mut row[..width as usize * 4];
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
                        .checked_mul(4)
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

/// A crop inside the announced maximum that also fits the fixed thumbnail bounds;
/// a later Constraints event may announce a larger maximum than `MAX_WIDTH` / `MAX_HEIGHT`.
fn crop_fits(maximum: (u32, u32), (x, y): (u32, u32), (width, height): (u32, u32)) -> bool {
    width != 0
        && height != 0
        && width <= MAX_WIDTH
        && height <= MAX_HEIGHT
        && x.checked_add(width).is_some_and(|right| right <= maximum.0)
        && y.checked_add(height)
            .is_some_and(|bottom| bottom <= maximum.1)
}

#[cfg(test)]
mod tests;
