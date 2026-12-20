//! A full-width viewport at 1:1 can show a range of the original rows.
//! Keep even the invisible rows for partial imports and future crop changes.
use super::{Rect, Swapped, fill_solid_rows};
use crate::{scale::surface::Placement, state::Surface};
use std::ops::Range;

impl Surface {
    pub(super) fn show_row_crop(&mut self, placement: Placement) -> bool {
        let (x, y, width, height) = placement.crop;
        if placement.fractional()
            || x != 0
            || y < 0
            || width <= 0
            || height <= 0
            || width != self.image_w
            || height >= self.image_h
            || y > self.image_h - height
            || placement.physical != (width, height)
            || !placement.transform.is_normal()
            || self.ten_bit
            || self.hdr.is_some()
            || self.lazy
            || self.held.is_some()
            || self.dma.current.is_some()
            || *self.current_color() != stilra_color::ColorDescription::default()
        {
            return false;
        }
        let stride = width as usize * 4;
        if self.pixels.len() != stride * self.image_h as usize {
            return false;
        }

        fill_solid_rows(self);
        let start = y as usize * stride;
        self.pixels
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
        parked.height = self.image_h;
        self.image_h = height;
        self.solid_rows.truncate(height as usize);
        true
    }

    /// Restore the usual two-image layout before swapping or replacing pixels.
    /// The empty parked record holds the full geometry while the crop is shown.
    pub(super) fn restore_row_crop(&mut self) -> Option<Range<usize>> {
        let parked = self.scaling.other.as_deref_mut()?;
        let bytes = self.pixels.backing_len();
        if self.scaling.gpu_pixels.is_some()
            || !parked.pixels.is_empty()
            || self.pixels.len() == bytes
        {
            return None;
        }
        let region = self.pixels.select_region(0..bytes);
        parked.pixels = std::mem::take(&mut self.pixels);
        Some(region)
    }
}
