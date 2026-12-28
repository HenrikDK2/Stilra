//! Layer, lock and named surfaces, buffer painting and damage tracking.
#![forbid(unsafe_code)]

use stilra_app_runtime::profiling;

#[cfg(feature = "ui")]
pub mod animations;
mod desktop_shell;
pub use desktop_shell::DesktopShell;
#[cfg(feature = "ui")]
mod cropped_surface;
#[cfg(feature = "ui")]
mod damage_surface;
#[cfg(feature = "ui")]
mod drag_icon;
#[cfg(feature = "ui")]
mod frost;
#[cfg(feature = "ui")]
pub use frost::{Frost, FrostRegion};
#[cfg(feature = "ui")]
pub mod motion;
#[cfg(feature = "ui")]
mod scroll_viewport;
#[cfg(feature = "ui")]
mod widget_surface;
#[cfg(feature = "ui")]
pub use cropped_surface::CroppedSurface;
#[cfg(feature = "ui")]
pub use damage_surface::{DamageSurface, bench_scroll, scroll_step};
#[cfg(feature = "ui")]
pub use drag_icon::DragIcon;
#[cfg(feature = "ui")]
pub use scroll_viewport::{SCROLL_FRAME_NS, ScrollDriver, ScrollFeed, ScrollView, ScrollViewport};
#[cfg(feature = "ui")]
pub use stilra_ui as ui;
pub mod keymap;
mod layer_dispatch;
mod layers;
mod lock_views;
mod named;
#[cfg(feature = "ui")]
pub use named::buffer_damage;
#[cfg(feature = "ui")]
pub mod pointer;
#[cfg(feature = "ui")]
mod solid_overlay;
pub use layers::{LayerViews, OutputModel, ViewFrame};
pub use lock_views::{LockViews, LockViewsOutputs, PrimaryHandler};
#[cfg(feature = "ui")]
pub use named::RegionBackdrop;
pub use named::{NamedView, ViewRole};
#[cfg(feature = "ui")]
pub use solid_overlay::SolidProtocols;

pub use desktop_shell::xdg_wm_base_versions;
#[cfg(feature = "ui")]
pub use named::Band;

pub use stilra_sys::memory::OutputMemory;
#[doc(hidden)]
pub use stilra_wlclient as wl;
pub use wl::{Size, layer::Layer};

/// Reusable native pixel array for painters that require a mutable slice.
///
/// ```
/// # use stilra_app_surfaces::{PixelCanvas, Size, OutputMemory};
/// # fn draw(memory: &mut OutputMemory) {
/// PixelCanvas::default().paint(Size::new(1, 1), memory, |pixels| pixels.fill(0xffffff));
/// # }
/// ```
#[derive(Default)]
pub struct PixelCanvas(Vec<u32>);

impl PixelCanvas {
    fn resize_exact(&mut self, len: usize) {
        if len > self.0.capacity() {
            self.0.reserve_exact(len - self.0.len());
        }

        self.0.resize(len, 0);

        if self.0.capacity() > len {
            self.0.shrink_to_fit();
        }
    }

    pub fn paint(&mut self, size: Size, target: &mut OutputMemory, paint: impl FnOnce(&mut [u32])) {
        self.resize_exact(size.area());
        paint(&mut self.0);
        target.copy_pixels(0, &self.0);
    }

    /// Paint into the retained canvas and copy only `bands` into `target`, or the
    /// entire canvas when `paint` returns `true`.
    #[cfg(feature = "ui")]
    pub fn paint_bands(
        &mut self,
        size: Size,
        target: &mut OutputMemory,
        bands: impl IntoIterator<Item = Band>,
        paint: impl FnOnce(&mut [u32]) -> bool,
    ) {
        self.resize_exact(size.area());

        if paint(&mut self.0) {
            target.copy_pixels(0, &self.0);
            return;
        }

        copy_bands(&self.0, size, target, bands);
    }

    /// Paint one rectangle of a buffer `stride` pixels wide.
    #[cfg(feature = "ui")]
    pub fn paint_band(
        &mut self,
        (area, stride): (ui::Rect, usize),
        target: &mut OutputMemory,
        paint: impl FnOnce(&mut [u32]),
    ) {
        let len = area.width as usize * area.height as usize;

        if len > self.0.capacity() {
            self.0.clear();
            self.0.reserve_exact(len);
        }

        self.0.resize(len, 0);
        paint(&mut self.0);
        damage_surface::write_band(area, stride, &self.0, |offset, pixels| {
            target.copy_pixels(offset, pixels);
        });
    }

    #[cfg(feature = "ui")]
    fn fill_region(&mut self, len: usize, color: u32) {
        if len > self.0.capacity() {
            self.0.clear();
            self.0.reserve_exact(len);
        }

        self.0.truncate(len);
        self.0.fill(color);
        self.0.resize(len, color);

        if self.0.capacity() > len {
            self.0.shrink_to_fit();
        }
    }

    #[cfg(feature = "ui")]
    fn write_region(
        &mut self,
        size: Size,
        target: &mut OutputMemory,
        backdrop: RegionBackdrop,
        fill_surroundings: bool,
        paint: impl FnOnce(&mut [u32]),
    ) {
        let RegionBackdrop { region, color } = backdrop;
        assert!(region.x >= 0 && region.y >= 0);
        assert!(region.right() <= size.width as i32 && region.bottom() <= size.height as i32);

        if region.is_empty() {
            if fill_surroundings {
                target.fill_pixels(0, size.area(), color);
            }

            return;
        }

        let stride = size.width as usize;
        let left = region.x as usize;
        let top = region.y as usize;
        let width = region.width as usize;
        let len = width * region.height as usize;
        self.fill_region(len, color);
        paint(&mut self.0);

        if width == stride {
            target.copy_pixels(top * stride, &self.0);

            if fill_surroundings {
                target.fill_pixels(0, top * stride, color);
                let end = top * stride + len;
                target.fill_pixels(end, size.area() - end, color);
            }

            return;
        }

        let mut end = 0;

        for (row, pixels) in self.0.chunks_exact(width).enumerate() {
            let start = (top + row) * stride + left;

            if fill_surroundings {
                target.fill_pixels(end, start - end, color);
            }

            target.copy_pixels(start, pixels);
            end = start + width;
        }

        if fill_surroundings {
            target.fill_pixels(end, size.area() - end, color);
        }
    }
}

#[cfg(feature = "ui")]
fn copy_bands(
    pixels: &[u32],
    size: Size,
    target: &mut OutputMemory,
    bands: impl IntoIterator<Item = Band>,
) {
    let stride = size.width as usize;
    let rows = size.height as usize;

    for band in bands {
        let area = band.physical;
        let left = area.x.clamp(0, stride as i32) as usize;
        let right = area.right().clamp(0, stride as i32) as usize;
        let top = area.y.clamp(0, rows as i32) as usize;
        let bottom = area.bottom().clamp(0, rows as i32) as usize;

        if left >= right || top >= bottom {
            continue;
        }

        let width = right - left;

        if left == 0 && width == stride {
            let start = top * stride;
            target.copy_pixels(start, &pixels[start..bottom * stride]);
            continue;
        }

        for row in top..bottom {
            let start = row * stride + left;
            target.copy_pixels(start, &pixels[start..start + width]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_canvas_uses_exact_capacity_on_grow_and_shrink() {
        let mut canvas = PixelCanvas::default();
        let small = Size::new(368, 143);
        let large = Size::new(368, 251);
        let (mut small_mem, _) = OutputMemory::new(small.area() * 4).unwrap();
        let (mut large_mem, _) = OutputMemory::new(large.area() * 4).unwrap();

        canvas.paint(small, &mut small_mem, |pixels| pixels.fill(0x1122_3344));
        assert_eq!(canvas.0.len(), small.area());
        assert_eq!(canvas.0.capacity(), small.area());

        // Steady-state paint preserves existing pixels without reallocation.
        let ptr = canvas.0.as_ptr();
        canvas.paint(small, &mut small_mem, |pixels| {
            assert_eq!(pixels[0], 0x1122_3344);
        });
        assert_eq!(canvas.0.as_ptr(), ptr);
        assert_eq!(canvas.0.capacity(), small.area());

        // Growing must allocate exact capacity instead of doubling.
        canvas.paint(large, &mut large_mem, |pixels| pixels.fill(0x5566_7788));
        assert_eq!(canvas.0.len(), large.area());
        assert_eq!(canvas.0.capacity(), large.area());

        // Shrinking must release excess capacity immediately.
        canvas.paint(small, &mut small_mem, |_| {});
        assert_eq!(canvas.0.len(), small.area());
        assert_eq!(canvas.0.capacity(), small.area());

        canvas.paint(Size::new(0, 0), &mut small_mem, |_| {});
        assert_eq!(canvas.0.len(), 0);
        assert_eq!(canvas.0.capacity(), 0);
    }
}
