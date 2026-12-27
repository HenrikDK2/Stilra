use std::sync::Arc;

use crate::{
    Frost, FrostRegion,
    ui::{Brush, Rect, Widgets},
    wl::{
        BufferData, Error, Globals, Scale, Size, SlotRing,
        wayland_client::{
            Dispatch, QueueHandle,
            protocol::{
                wl_buffer::WlBuffer,
                wl_compositor::WlCompositor,
                wl_region::WlRegion,
                wl_shm::{Format, WlShm},
                wl_shm_pool::WlShmPool,
                wl_subcompositor::WlSubcompositor,
                wl_subsurface::WlSubsurface,
                wl_surface::WlSurface,
            },
        },
        wayland_protocols::wp::viewporter::client::{
            wp_viewport::WpViewport, wp_viewporter::WpViewporter,
        },
    },
};

use stilra_wlclient::wayland_protocols::ext::background_effect::v1::client::
    ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;

const BAND_ROWS: i32 = 64;

/// A synchronized child that displays a movable crop from a retained image.
///
/// ```no_run
/// use stilra_app_surfaces::{CroppedSurface, ui::Rect};
/// fn pan(child: &mut CroppedSurface) {
///     // Present this crop on the next parent commit.
///     child.crop((20, 40), Rect::new(0, 100, 800, 600));
/// }
/// ```
pub struct CroppedSurface {
    child: WlSurface,
    role: WlSubsurface,
    viewport: WpViewport,
    buffers: SlotRing,
    pixels: Vec<u32>,
    size: Size,
    last_crop: Option<(Rect, Rect)>,
    frost_region: FrostRegion,
}

impl CroppedSurface {
    pub fn new<D>(
        globals: &Globals,
        compositor: &WlCompositor,
        parent: &WlSurface,
        queue: &QueueHandle<D>,
    ) -> Option<Self>
    where
        D: Dispatch<WlSubcompositor, ()>
            + Dispatch<WlSubsurface, ()>
            + Dispatch<WpViewporter, ()>
            + Dispatch<WpViewport, ()>
            + Dispatch<WlSurface, ()>
            + Dispatch<WlRegion, ()>
            + 'static,
    {
        let subcompositor: WlSubcompositor = globals.bind(queue, 1).ok()?;
        let viewporter: WpViewporter = globals.bind(queue, 1).ok()?;
        let child = compositor.create_surface(queue, ());
        let role = subcompositor.get_subsurface(&child, parent, queue, ());
        let viewport = viewporter.get_viewport(&child, queue, ());
        let region = compositor.create_region(queue, ());
        child.set_input_region(Some(&region));
        region.destroy();
        subcompositor.destroy();
        viewporter.destroy();

        Some(Self {
            child,
            role,
            viewport,
            buffers: SlotRing::new(Format::Argb8888),
            pixels: Vec::new(),
            size: Size::new(0, 0),
            last_crop: None,
            frost_region: FrostRegion::default(),
        })
    }

    /// Select XRGB only before the first draw. A reused child keeps its
    /// existing ring, including any buffers still owned by the compositor.
    pub(crate) fn for_opaque_rows(mut self) -> Self {
        if self.size.width == 0 {
            self.buffers = SlotRing::new(Format::Xrgb8888);
        }
        self
    }

    /// Replaces the retained pixels. A crop must be queued before the parent commits.
    pub fn draw<D>(
        &mut self,
        backing: (&WlShm, &QueueHandle<D>),
        area: Rect,
        paint: impl FnMut(&mut [u32], Rect),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlBuffer, Arc<BufferData>> + Dispatch<WlShmPool, ()> + 'static,
    {
        self.draw_rows(backing, area, (1, 0), paint)
    }

    pub(crate) fn draw_rows<D>(
        &mut self,
        (shm, queue): (&WlShm, &QueueHandle<D>),
        area: Rect,
        (height, scroll): (i32, i32),
        mut paint: impl FnMut(&mut [u32], Rect),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlBuffer, Arc<BufferData>> + Dispatch<WlShmPool, ()> + 'static,
    {
        let size = Size::new(area.width as u32, area.height as u32);
        let Some(slot) = self.buffers.acquire(shm, queue, size)? else {
            return Ok(false);
        };

        let width = area.width as usize;

        self.pixels
            .resize(width * area.height.clamp(0, BAND_ROWS) as usize, 0);
        for band in bands(area, height, scroll) {
            let pixels = &mut self.pixels[..width * band.height as usize];
            paint(pixels, band);
            slot.memory()
                .copy_pixels((band.y - area.y) as usize * width, pixels);
        }

        slot.attach(&self.child);
        self.child.damage_buffer(0, 0, area.width, area.height);
        self.size = size;
        self.last_crop = None;

        Ok(true)
    }

    /// Selects a source rectangle in buffer pixels and its parent-relative position.
    pub fn crop(&mut self, position: (i32, i32), source: Rect) {
        let destination = Rect::new(position.0, position.1, source.width, source.height);
        self.present(destination, source);
    }

    /// Paint a bounded, input-transparent glass layer for the next parent commit.
    pub fn paint_frosted<D>(
        &mut self,
        (shm, queue, frost): (&WlShm, &QueueHandle<D>, &Frost),
        destination: Rect,
        scale: Scale,
        mut widgets: Widgets<'_>,
        draw: impl FnOnce(&mut Brush),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlShmPool, ()>
            + Dispatch<WlRegion, ()>
            + Dispatch<ExtBackgroundEffectSurfaceV1, ()>
            + 'static,
    {
        let area = Rect::new(0, 0, destination.width, destination.height);
        let source = area.scaled(scale);
        let size = Size::new(source.width as u32, source.height as u32);
        let Some(slot) = self.buffers.acquire(shm, queue, size)? else {
            return Ok(false);
        };

        let count = size.area();
        if self.pixels.capacity() == 0 {
            self.pixels = vec![0; count];
        } else {
            self.pixels.resize(count, 0);
            self.pixels.fill(0);
        }
        widgets.begin_frost(frost.supported());
        widgets.draw(&mut self.pixels, area, scale, draw);
        frost.stage(
            &mut self.frost_region,
            &self.child,
            queue,
            widgets.frost_shapes(),
            (0, 0),
        );
        slot.memory().copy_pixels(0, &self.pixels);
        slot.attach(&self.child);
        self.child.damage_buffer(0, 0, source.width, source.height);
        self.size = size;

        if self.last_crop == Some((destination, source)) {
            self.child.commit();
        } else {
            self.present(destination, source);
        }

        Ok(true)
    }

    fn present(&mut self, destination: Rect, source: Rect) {
        let key = (destination, source);

        if self.last_crop == Some(key)
            || source.is_empty()
            || source.x < 0
            || source.y < 0
            || source.right() as u32 > self.size.width
            || source.bottom() as u32 > self.size.height
        {
            return;
        }

        let previous = self.last_crop.map(|(destination, _)| destination);

        if previous.is_none_or(|old| (old.x, old.y) != (destination.x, destination.y)) {
            self.role.set_position(destination.x, destination.y);
        }

        if self.last_crop.is_none_or(|(_, old)| old != source) {
            self.viewport.set_source(
                source.x.into(),
                source.y.into(),
                source.width.into(),
                source.height.into(),
            );
        }

        if previous
            .is_none_or(|old| (old.width, old.height) != (destination.width, destination.height))
        {
            self.viewport
                .set_destination(destination.width, destination.height);
        }

        self.child.commit();
        self.last_crop = Some(key);
    }

    /// Unmaps the child and reports whether it previously displayed pixels.
    pub fn hide(&mut self) -> bool {
        if self.last_crop.take().is_some() {
            self.child.attach(None, 0, 0);
            self.child.commit();
            self.buffers.free_memory();
            hide_scratch(&mut self.pixels, self.size);
            true
        } else {
            false
        }
    }

    pub fn trim(&mut self) {
        self.buffers.trim_released();
    }

    // PERF: P-cropped-free-memory
    /// Drops backing SHM buffers and scratch storage when hidden (unmapping first if visible).
    pub fn free_memory(&mut self) {
        if !self.hide() {
            self.buffers.free_memory();
            hide_scratch(&mut self.pixels, self.size);
        }
    }
}

impl Drop for CroppedSurface {
    fn drop(&mut self) {
        self.frost_region = FrostRegion::default();
        self.viewport.destroy();
        self.role.destroy();
        self.child.destroy();
    }
}

/// Keep one scroll band for repeated hover changes. A hidden frosted overlay
/// can have a whole window of scratch pixels that no crop reads again.
fn hide_scratch(pixels: &mut Vec<u32>, size: Size) {
    if pixels.capacity() > size.width as usize * BAND_ROWS as usize {
        // Free the allocation, not only the contents.
        drop(std::mem::take(pixels));
    } else {
        pixels.clear();
    }
}

#[test]
fn closing_glass_releases_window_storage_and_hover_reuses_a_band() {
    for scale in [1, 2] {
        let size = Size::new(1920 * scale, 1080 * scale);
        let mut pixels = vec![0; size.area()];
        hide_scratch(&mut pixels, size);
        assert_eq!(pixels.capacity(), 0);
    }

    let size = Size::new(944, 32);
    let mut pixels = vec![0; size.area()];
    hide_scratch(&mut pixels, size);
    assert!(pixels.is_empty());
    assert_eq!(pixels.capacity(), size.area());
}

// End each band at a row boundary so text and icons need painting only
// once per row. Taller rows still use bounded scratch space.
fn bands(area: Rect, height: i32, scroll: i32) -> impl Iterator<Item = Rect> {
    let mut top = area.y;
    let pitch = if (1..=BAND_ROWS).contains(&height) {
        height
    } else {
        1
    };
    let step = BAND_ROWS - BAND_ROWS % pitch;
    let mut rows = BAND_ROWS - (scroll.rem_euclid(pitch) + BAND_ROWS) % pitch;
    std::iter::from_fn(move || {
        if top >= area.bottom() {
            return None;
        }
        let band = Rect::new(area.x, top, area.width, (area.bottom() - top).min(rows));
        top = band.bottom();
        rows = step;
        Some(band)
    })
}

#[test]
fn list_bands_cover_the_crop_without_splitting_rows_that_fit() {
    let area = Rect::new(13, 17, 211, 1278);
    for height in [0, -1, 65, i32::MAX] {
        assert_eq!(
            bands(area, height, i32::MAX).next().unwrap().height,
            BAND_ROWS
        );
    }
    assert!(bands(Rect::default(), 42, 0).next().is_none());
    for height in [1, 16, 34, 38, 42, 52, 64, 70] {
        for scroll in 0..height {
            let mut y = area.y;
            for band in bands(area, height, scroll) {
                assert_eq!((band.x, band.y, band.width), (area.x, y, area.width));
                assert!((1..=BAND_ROWS).contains(&band.height));
                y = band.bottom();
                if height <= BAND_ROWS && y < area.bottom() {
                    assert_eq!((scroll + y - area.y) % height, 0);
                }
            }
            assert_eq!(y, area.bottom());
        }
    }
}
