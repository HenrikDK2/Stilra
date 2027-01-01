//! A full-width viewport at 1:1 can show a range of the original rows.
//! Keep even the invisible rows for partial imports and future crop changes.
use super::{Rect, Swapped, fill_solid_rows};
use crate::commit::color::ColorSurfaceOps as _;
use crate::{scale::surface::Placement, state::Surface};
use std::ops::Range;

/// `Surface` operations of this module.
pub(crate) trait ScaledCropSurfaceOps {
    fn show_row_crop(&mut self, placement: Placement) -> bool;

    /// Restore the usual two-image layout before swapping or replacing pixels.
    /// The empty parked record holds the full geometry while the crop is shown.
    fn restore_row_crop(&mut self) -> Option<Range<usize>>;
}

impl ScaledCropSurfaceOps for Surface {
    fn show_row_crop(&mut self, placement: Placement) -> bool {
        let (x, y, width, height) = placement.crop;
        if placement.fractional()
            || x != 0
            || y < 0
            || width <= 0
            || height <= 0
            || width != self.image.w
            || height >= self.image.h
            || y > self.image.h - height
            || placement.physical != (width, height)
            || !placement.transform.is_normal()
            || self.image.ten_bit
            || self.image.hdr.is_some()
            || self.image.upload.lazy
            || self.held.is_some()
            || self.dma.current.is_some()
            || *self.current_color() != stilra_color::ColorDescription::default()
        {
            return false;
        }
        let stride = width as usize * 4;
        if self.image.pixels.len() != stride * self.image.h as usize {
            return false;
        }

        fill_solid_rows(self);
        let start = y as usize * stride;
        self.image
            .pixels
            .select_region(start..start + height as usize * stride);
        // begin_scaled_import invalidates the previous target on crop changes.
        let parked = self.scaling.other.get_or_insert_with(|| {
            Box::new(Swapped {
                pixels: Default::default(),
                width: 0,
                height: 0,
            })
        });
        if (parked.width, parked.height) == placement.physical {
            self.damage.project(|rect| placement.physical_damage(rect));
        } else {
            self.damage.clear();
            self.damage.add(Rect::new(0, 0, width, height));
        }
        parked.pixels = Default::default();
        parked.width = width;
        parked.height = self.image.h;
        self.image.h = height;
        self.image.solid_rows.truncate(height as usize);
        true
    }

    fn restore_row_crop(&mut self) -> Option<Range<usize>> {
        let parked = self.scaling.other.as_deref_mut()?;
        let bytes = self.image.pixels.backing_len();
        if self.scaling.gpu_pixels.is_some()
            || !parked.pixels.is_empty()
            || self.image.pixels.len() == bytes
        {
            return None;
        }
        let region = self.image.pixels.select_region(0..bytes);
        parked.pixels = std::mem::take(&mut self.image.pixels);
        Some(region)
    }
}
