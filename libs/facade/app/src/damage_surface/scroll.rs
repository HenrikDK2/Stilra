//! Scroll-region copies and repaint bounds for `DamageSurface`.

use stilra_ui::{Damage, Rect};
use stilra_wlclient::{
    BufferedFrame, FrameTicket,
    wayland_client::{Dispatch, protocol::wl_callback::WlCallback},
};

use super::History;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Scroll {
    pub(super) area: Rect,
    pub(super) position: i32,
    pub(super) highlight: Option<Rect>,
}

impl Scroll {
    pub(super) fn repaint(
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

pub(super) fn scroll_slot<D: Dispatch<WlCallback, FrameTicket> + 'static>(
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
