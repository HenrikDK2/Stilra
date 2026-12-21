//! Which placements of a client's GPU buffer the renderer can draw without a CPU copy.
use super::MAX_SIDE;
use crate::{handlers::linux_dmabuf::Image, scale::surface::Placement, state::Rect};

impl Image {
    pub(crate) fn samples_placement(&self, placement: Placement) -> bool {
        let size = (self.width, self.height);
        let (x, y, width, height) = placement.crop;

        if size.0 > MAX_SIDE || size.1 > MAX_SIDE {
            return false;
        }

        placement.is_identity(size)
            || (matches!(&self.format, b"AR24" | b"XR24" | b"AB24" | b"XB24")
                && !placement.fractional()
                && placement.transform.is_normal()
                && x >= 0
                && y >= 0
                && width > 0
                && height > 0
                && width <= size.0 - x
                && height <= size.1 - y
                && placement.physical.0 > 0
                && placement.physical.1 > 0)
    }

    /// Whether a converted buffer can be drawn as `placement`: part of it pixel for pixel, or
    /// the whole buffer at another size. `converted_area` is where the buffer goes.
    pub(crate) fn converts_placement(&self, placement: Placement) -> bool {
        let size = (self.width, self.height);
        let (x, y, width, height) = placement.crop;

        placement.is_identity(size)
            || (self.yuv.is_none()
                && size.0 <= MAX_SIDE
                && size.1 <= MAX_SIDE
                && placement.transform.is_normal()
                && !placement.fractional()
                && placement.physical.0 > 0
                && placement.physical.1 > 0
                && (placement.crop == (0, 0, size.0, size.1)
                    || (placement.physical == (width, height)
                        && x >= 0
                        && y >= 0
                        && width <= size.0 - x
                        && height <= size.1 - y)))
    }

    /// Whether the converted buffer is scaled without filtering, as the CPU path scales
    /// packed ten-bit pixels. Half-float ones have no CPU path and are filtered.
    pub(crate) fn steps_texels(&self, placement: Placement) -> bool {
        self.ten_bit()
            && !self.half_float()
            && placement.physical != (placement.crop.2, placement.crop.3)
    }

    /// Where the whole converted buffer lies when `placement` is drawn at `origin`. A cropped
    /// buffer reaches past the placed image, which clips it, so its texels keep their pixels.
    pub(crate) fn converted_area(&self, placement: Placement, origin: (i32, i32)) -> Rect {
        let (x, y, width, height) = placement.crop;

        if placement.physical == (width, height) {
            Rect::new(origin.0 - x, origin.1 - y, self.width, self.height)
        } else {
            Rect::new(
                origin.0,
                origin.1,
                placement.physical.0,
                placement.physical.1,
            )
        }
    }
}
