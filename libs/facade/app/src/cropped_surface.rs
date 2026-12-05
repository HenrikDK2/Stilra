use std::sync::Arc;

use crate::{
    ui::Rect,
    wl::{
        BufferData, Error, Globals, Size, SlotRing,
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

/// A synchronized child that displays a movable crop from a retained image.
///
/// ```no_run
/// use stilra_app::{CroppedSurface, ui::Rect};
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
    last_crop: Option<((i32, i32), Rect)>,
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
        })
    }

    /// Replaces the retained pixels. A crop must be queued before the parent commits.
    pub fn draw<D>(
        &mut self,
        (shm, queue): (&WlShm, &QueueHandle<D>),
        area: Rect,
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

        for top in (area.y..area.bottom()).step_by(64) {
            let band = Rect::new(area.x, top, area.width, (area.bottom() - top).min(64));
            self.pixels.resize(width * band.height as usize, 0);
            paint(&mut self.pixels, band);
            slot.memory()
                .copy_pixels((top - area.y) as usize * width, &self.pixels);
        }

        slot.attach(&self.child);
        self.child.damage_buffer(0, 0, area.width, area.height);
        self.size = size;
        self.last_crop = None;

        Ok(true)
    }

    /// Selects a source rectangle in buffer pixels and its parent-relative position.
    pub fn crop(&mut self, position: (i32, i32), source: Rect) {
        let key = (position, source);

        if self.last_crop == Some(key)
            || source.is_empty()
            || source.x < 0
            || source.y < 0
            || source.right() as u32 > self.size.width
            || source.bottom() as u32 > self.size.height
        {
            return;
        }

        self.role.set_position(position.0, position.1);
        self.viewport.set_source(
            source.x.into(),
            source.y.into(),
            source.width.into(),
            source.height.into(),
        );
        self.viewport.set_destination(source.width, source.height);
        self.child.commit();
        self.last_crop = Some(key);
    }

    /// Unmaps the child and reports whether it previously displayed pixels.
    pub fn hide(&mut self) -> bool {
        if self.last_crop.take().is_some() {
            self.child.attach(None, 0, 0);
            self.child.commit();
            self.buffers.free_memory();
            true
        } else {
            false
        }
    }

    pub fn trim(&mut self) {
        self.buffers.trim_released();
    }
}

impl Drop for CroppedSurface {
    fn drop(&mut self) {
        self.viewport.destroy();
        self.role.destroy();
        self.child.destroy();
    }
}
