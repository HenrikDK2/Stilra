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
    pub fn paint(&mut self, size: Size, target: &mut OutputMemory, paint: impl FnOnce(&mut [u32])) {
        self.0.resize(size.area(), 0);
        paint(&mut self.0);
        target.copy_pixels(0, &self.0);
    }

    /// Paint one rectangle of a buffer `stride` pixels wide.
    #[cfg(feature = "ui")]
    pub fn paint_band(
        &mut self,
        (area, stride): (ui::Rect, usize),
        target: &mut OutputMemory,
        paint: impl FnOnce(&mut [u32]),
    ) {
        self.0.resize(area.width as usize * area.height as usize, 0);
        paint(&mut self.0);
        damage_surface::write_band(area, stride, &self.0, |offset, pixels| {
            target.copy_pixels(offset, pixels);
        });
    }

    #[cfg(feature = "ui")]
    fn fill_region(&mut self, len: usize, color: u32) {
        self.0.truncate(len);
        self.0.fill(color);
        self.0.resize(len, color);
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
