//! Paint the smallest dirty regions into released Wayland buffers.

use std::sync::Arc;

use stilra_ui::{Damage, Rect};
use stilra_wlclient::{
    BufferData, BufferedFrame, BufferedSurface, FrameTicket, Size, SurfaceDamage, SurfaceScale,
    wayland_client::{
        Dispatch, QueueHandle,
        protocol::{
            wl_buffer::WlBuffer,
            wl_callback::WlCallback,
            wl_shm::{Format, WlShm},
            wl_shm_pool::WlShmPool,
            wl_surface::WlSurface,
        },
    },
};

#[derive(Default)]
struct History {
    initialized: bool,
    dirty: Damage,
    scroll: Option<Scroll>,
    sequence: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Scroll {
    area: Rect,
    position: i32,
    highlight: Option<Rect>,
}

impl Scroll {
    fn repaint(
        self,
        previous: Option<Self>,
        stride: usize,
        scale: stilra_wlclient::Scale,
        dirty: &mut Damage,
        mut copy: impl FnMut(usize, usize, usize),
    ) {
        let Some(previous) = previous.filter(|previous| previous.area == self.area) else {
            dirty.add(self.area);
            return;
        };

        let delta = self.position - previous.position;

        if delta == 0 {
            return;
        }

        // opt-switch: owner=lead since=2026-12-17
        let blit = if stilra_sys::opt!("scroll-blit-fractional") {
            stilra_sys::opt_active!("scroll-blit-fractional");
            delta % scroll_step(scale) == 0
        } else {
            scale.is_integer()
        };

        if !blit
            || delta.unsigned_abs() >= self.area.height as u32
            || dirty.rects().iter().any(|rect| rect.intersects(self.area))
        {
            dirty.add(self.area);
            return;
        }

        let area = self.area.scaled(scale);
        let shift = scale.physical(delta);
        let first = area.y.max(area.y - shift);
        let last = area.bottom().min(area.bottom() - shift);
        let row = |y: i32| y as usize * stride + area.x as usize;

        if shift > 0 {
            for y in first..last {
                copy(row(y + shift), row(y), area.width as usize);
            }
        } else {
            for y in (first..last).rev() {
                copy(row(y + shift), row(y), area.width as usize);
            }
        }

        let exposed = if delta > 0 {
            self.area.bottom() - delta
        } else {
            self.area.y
        };
        dirty.add(Rect::new(
            self.area.x,
            exposed,
            self.area.width,
            delta.abs(),
        ));

        if let Some(old) = previous.highlight {
            let moved = Rect::new(old.x, old.y - delta, old.width, old.height);
            dirty.add(moved.intersection(self.area));
        }

        if let Some(new) = self.highlight {
            dirty.add(new.intersection(self.area));
        }
    }
}

/// Smallest logical scroll change that is a whole number of physical pixels at `scale`
/// (1 for integer scales, 2 at 1.5, 4 at 1.25). Content that scrolls by a multiple of it
/// rounds the same way before and after, so a row copy equals a repaint.
pub fn scroll_step(scale: stilra_wlclient::Scale) -> i32 {
    let units = scale.units();
    let unit = stilra_wlclient::Scale::ONE.units();
    let (mut a, mut b) = (units, unit);

    while b != 0 {
        (a, b) = (b, a % b);
    }

    (unit / a) as i32
}

/// Moves a scroll region from `from` to `to` in `pixels` (physical, `stride` wide), calling
/// `paint` for each logical rectangle that still needs drawing. For benchmarks.
#[doc(hidden)]
pub fn bench_scroll(
    pixels: &mut [u32],
    (area, from, to): (Rect, i32, i32),
    (stride, scale): (usize, stilra_wlclient::Scale),
    mut paint: impl FnMut(&mut [u32], Rect),
) {
    let old = Scroll {
        area,
        position: from,
        highlight: None,
    };
    let new = Scroll {
        position: to,
        ..old
    };
    let mut dirty = Damage::default();
    new.repaint(
        Some(old),
        stride,
        scale,
        &mut dirty,
        |source, target, count| {
            pixels.copy_within(source..source + count, target);
        },
    );

    for &rect in dirty.rects() {
        paint(pixels, rect);
    }
}

/// Repaints stale portions of each SHM slot with bounded scratch storage.
///
/// ```
/// use stilra_app::DamageSurface;
/// let mut target = DamageSurface::new(None);
/// target.trim();
/// ```
pub struct DamageSurface {
    target: BufferedSurface<History>,
    pixels: Vec<u32>,
    size: Size,
    scroll: Option<Scroll>,
    presented_scroll: Option<Scroll>,
    sequence: u64,
    alternate: bool,
}

impl DamageSurface {
    pub fn new(scale: Option<SurfaceScale>) -> Self {
        let mut builder = BufferedSurface::builder().format(Format::Argb8888);

        if let Some(scale) = scale {
            builder = builder.scale(scale);
        }

        Self {
            target: builder.build(),
            pixels: Vec::new(),
            size: Size::new(0, 0),
            scroll: None,
            presented_scroll: None,
            sequence: 0,
            alternate: false,
        }
    }

    pub fn scale(&self) -> stilra_wlclient::Scale {
        self.target.scale()
    }

    pub fn ready(&self) -> bool {
        self.target.ready()
    }

    /// Allow one early paint for damage from a discrete key or button event.
    pub fn request_input_repaint(&mut self) {
        self.target.request_input_repaint();
    }

    /// Check paint eligibility separately from callback completion.
    pub fn can_repaint(&self, size: Size) -> bool {
        self.target.can_repaint(size)
    }

    pub fn trim(&mut self) {
        self.target.trim_released();
    }

    /// Sets a scroll region whose contents translate vertically as `position` changes.
    /// Pass the current highlight if it stays under the pointer during a scroll.
    /// Issue normal damage when pixels within the region otherwise change.
    pub fn scroll_region(&mut self, area: Rect, position: i32, highlight: Option<Rect>) {
        self.scroll = Some(Scroll {
            area,
            position,
            highlight,
        });
    }

    /// Benchmarks a copy between two buffer slots when scroll content moves.
    pub fn alternate_scroll_buffers(&mut self) {
        self.alternate = true;
    }

    pub fn paint<D>(
        &mut self,
        (surface, size): (&WlSurface, Size),
        (shm, queue): (&WlShm, &QueueHandle<D>),
        damage: &mut Damage,
        mut draw: impl FnMut(&mut [u32], Rect),
    ) -> Result<Option<usize>, stilra_wlclient::Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        let scrolled = self.scroll.filter(|scroll| {
            self.presented_scroll
                .is_none_or(|old| old.area != scroll.area || old.position != scroll.position)
        });

        if (damage.is_empty() && scrolled.is_none()) || !self.can_repaint(size) {
            return Ok(None);
        }

        let scale = self.target.scale();
        let full = Rect::new(0, 0, size.width as i32, size.height as i32);
        let mut changes = *damage;

        if self.size != size {
            changes.add(full);
        }

        let sequence = self.sequence;
        let alternate = self.alternate && scrolled.is_some() && self.presented_scroll.is_some();
        let previous = |slot: &History| slot.sequence == sequence;
        let Some(mut frame) = self
            .target
            .acquire_away_from(surface, size, shm, queue, |slot| {
                alternate && previous(slot)
            })?
        else {
            return Ok(None);
        };
        let width = frame.size().width as usize;
        let slots = frame.slot_count();
        frame.update_history(|slot| {
            for &rect in changes.rects() {
                slot.dirty.add(rect);
            }
        });

        let scroll = self
            .scroll
            .filter(|scroll| scroll.area == scroll.area.intersection(full));
        if let Some(scroll) = scroll {
            scroll_slot(
                &mut frame,
                scroll,
                (width, scale),
                alternate.then_some(sequence),
            );
        }

        let (memory, history) = frame.pixels();

        if !history.initialized {
            history.dirty.add(full);
        }

        for &rect in history.dirty.rects() {
            let rect = rect.intersection(full);

            for top in (rect.y..rect.bottom()).step_by(64) {
                let band = Rect::new(rect.x, top, rect.width, (rect.bottom() - top).min(64));
                let physical = band.scaled(scale);
                let band_width = physical.width as usize;
                let count = band_width * physical.height as usize;

                if count == 0 {
                    continue;
                }

                self.pixels.resize(count, 0);
                draw(&mut self.pixels, band);

                write_band(physical, width, &self.pixels, |offset, pixels| {
                    memory.copy_pixels(offset, pixels);
                });
            }
        }

        history.initialized = true;
        self.sequence = sequence.wrapping_add(1);
        history.sequence = self.sequence;
        history.scroll = self.scroll;
        history.dirty.clear();

        if let Some(scroll) = scrolled {
            changes.add(scroll.area);
        }

        // A reused slot may need older repairs. Only current changes belong
        // to the compositor, including the translated scroll region.
        crate::profiling::first_commit();
        frame.present_regions(regions(&changes, full, scale));
        self.size = size;
        self.presented_scroll = self.scroll;
        damage.clear();

        Ok(Some(slots))
    }
}

fn write_band(area: Rect, stride: usize, pixels: &[u32], mut write: impl FnMut(usize, &[u32])) {
    let width = area.width as usize;
    let first = area.y as usize * stride + area.x as usize;
    if area.x == 0 && width == stride {
        write(first, pixels);
        return;
    }

    for (index, row) in pixels.chunks_exact(width).enumerate() {
        write(first + index * stride, row);
    }
}

fn scroll_slot<D: Dispatch<WlCallback, FrameTicket> + 'static>(
    frame: &mut BufferedFrame<'_, History, D>,
    scroll: Scroll,
    (width, scale): (usize, stilra_wlclient::Scale),
    previous: Option<u64>,
) {
    let copied = previous.is_some_and(|sequence| {
        frame
            .copy_from(
                |slot| slot.sequence == sequence,
                |memory, history, source, earlier| {
                    if earlier
                        .dirty
                        .rects()
                        .iter()
                        .any(|rect| rect.intersects(scroll.area))
                    {
                        return false;
                    }

                    scroll.repaint(
                        earlier.scroll,
                        width,
                        scale,
                        &mut history.dirty,
                        |from, to, count| {
                            memory.copy_from(to, source, from, count);
                        },
                    );
                    true
                },
            )
            .unwrap_or(false)
    });

    if !copied {
        let (memory, history) = frame.pixels();
        scroll.repaint(
            history.scroll,
            width,
            scale,
            &mut history.dirty,
            |from, to, count| {
                memory.move_pixels(from, to, count);
            },
        );
    }
}

fn regions(
    changes: &Damage,
    full: Rect,
    scale: stilra_wlclient::Scale,
) -> impl Iterator<Item = SurfaceDamage> {
    changes
        .rects()
        .iter()
        .map(move |rect| rect.intersection(full))
        .filter(|rect| !rect.is_empty())
        .map(move |rect| crate::buffer_damage(rect, scale))
}

#[cfg(test)]
mod tests;
