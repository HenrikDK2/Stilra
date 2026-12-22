//! Paint what a buffer lacks in bands, so a large window needs no second copy of its pixels.

use super::{
    Arc, BufferData, Dispatch, Error, FrameTicket, NamedView, OutputMemory, QueueHandle, Rect,
    Scale, Shown, Size, WlBuffer, WlCallback, WlShm, WlShmPool,
};
use stilra_ui::Damage;

/// A band holds about this many pixels, 512 KiB: a dialog is one band, and the bands of a
/// window stay in the processor cache.
const BAND_PIXELS: i32 = 1 << 17;
/// Shorter bands would draw most rows of a list twice.
const MIN_ROWS: i32 = 64;

/// A part of a surface and the rectangle it takes in the buffer. At the right and bottom
/// edge that includes the padding of a buffer larger than the scaled surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Band {
    pub(crate) logical: Rect,
    pub(crate) physical: Rect,
}

/// Cut `area` of a `logical` surface with a buffer of `physical` pixels into bands.
fn cut(
    area: Rect,
    logical: Size,
    physical: Size,
    scale: Scale,
) -> impl Iterator<Item = Band> + use<> {
    let (right, bottom) = (logical.width as i32, logical.height as i32);
    let area = area.intersection(Rect::new(0, 0, right, bottom));
    let width = scale.physical(area.width).max(1);
    let rows = scale.logical_ceil(BAND_PIXELS / width).max(MIN_ROWS);

    (area.y..area.bottom())
        .step_by(rows as usize)
        .map(move |top| {
            let logical = Rect::new(area.x, top, area.width, rows.min(area.bottom() - top));
            let mut band = logical.scaled(scale);

            if logical.right() == right {
                band.width = physical.width as i32 - band.x;
            }

            if logical.bottom() == bottom {
                band.height = physical.height as i32 - band.y;
            }

            Band {
                logical,
                physical: band,
            }
        })
}

impl Shown {
    /// `damage` of a surface of size `logical` is about to be presented, all of it if `None`.
    pub(super) fn change(&mut self, damage: Option<Rect>, logical: Size) {
        let full = Rect::new(0, 0, logical.width as i32, logical.height as i32);

        if let Some(stale) = &mut self.stale {
            stale.add(damage.unwrap_or(full));
        }
    }
}

impl<K: Copy + Send + Sync + 'static> NamedView<K> {
    /// Retry after release if all slots are busy. The closure gets the buffer, its size and
    /// the bands it lacks, and writes all of their pixels.
    pub(crate) fn paint_bands<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        draw: impl FnOnce(&mut OutputMemory, Size, &mut dyn Iterator<Item = Band>),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        let (logical, scale) = (self.logical, self.scale());

        self.paint_slot(shm, queue, |physical, memory, shown| {
            let lacking = shown.stale.take().unwrap_or_else(|| {
                let mut all = Damage::default();
                all.add(Rect::new(0, 0, logical.width as i32, logical.height as i32));
                all
            });
            let mut bands = lacking
                .rects()
                .iter()
                .flat_map(|&area| cut(area, logical, physical, scale));
            draw(memory, physical, &mut bands);

            *shown = Shown {
                backdrop: None,
                stale: Some(Damage::default()),
            };
        })
    }
}

#[cfg(test)]
mod tests;
