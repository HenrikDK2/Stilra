//! Keyed input routing and buffered presentation for transient views.
use crate::{OutputMemory, wl::*};
#[cfg(feature = "ui")]
use crate::{PixelCanvas, SolidProtocols, solid_overlay::SolidOverlay};
use std::sync::Arc;
#[cfg(feature = "ui")]
use stilra_ui::Rect;
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_callback::WlCallback,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};

use wayland_protocols::wp::{
    fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1,
    viewporter::client::wp_viewport::WpViewport,
};

/// A role accepted by a named view. Pass a layer or popup directly to `new`.
pub enum ViewRole {
    Layer(LayerSurface),
    Popup(Popup),
}

impl From<LayerSurface> for ViewRole {
    fn from(role: LayerSurface) -> Self {
        Self::Layer(role)
    }
}

impl From<Popup> for ViewRole {
    fn from(role: Popup) -> Self {
        Self::Popup(role)
    }
}

impl ViewRole {
    fn surface(&self) -> &WlSurface {
        match self {
            Self::Layer(role) => role.surface(),
            Self::Popup(role) => role.surface(),
        }
    }
}

/// One scaled layer or popup. Its key routes seat and configure events.
///
/// ```ignore
/// let mut picker = NamedView::new(Kind::Picker, layer, &scaling, &queue);
/// let target = picker.hit(pointer_surface);
/// ```
pub struct NamedView<K> {
    key: K,
    #[cfg(feature = "ui")]
    solid: Option<SolidOverlay>,
    target: BufferedSurface<Option<RegionBackdrop>>,
    role: ViewRole,
    logical: Size,
    dirty: bool,
}

#[cfg(feature = "ui")]
#[derive(Clone, Copy, PartialEq, Eq)]
/// The logical content bounds and uniform premultiplied ARGB surrounding them.
///
/// ```
/// use stilra_app::{RegionBackdrop, ui::Rect};
/// let backdrop = RegionBackdrop { region: Rect::new(10, 10, 40, 40), color: 0x66000000 };
/// ```
pub struct RegionBackdrop {
    pub region: Rect,
    pub color: u32,
}

#[cfg(not(feature = "ui"))]
type RegionBackdrop = ();

impl<K: Copy + Send + Sync + 'static> NamedView<K> {
    pub fn new<D>(
        key: K,
        role: impl Into<ViewRole>,
        scaling: &Scaling,
        queue: &QueueHandle<D>,
    ) -> Self
    where
        D: ScaleHandler<Key = K>
            + Dispatch<WpFractionalScaleV1, scale::ScaleData<K>>
            + Dispatch<WpViewport, ()>,
    {
        Self::with_slots(key, role, scaling, queue, 2)
    }

    /// Limit live buffers, for example to one per full-output picker overlay.
    pub fn with_slots<D>(
        key: K,
        role: impl Into<ViewRole>,
        scaling: &Scaling,
        queue: &QueueHandle<D>,
        slots: usize,
    ) -> Self
    where
        D: ScaleHandler<Key = K>
            + Dispatch<WpFractionalScaleV1, scale::ScaleData<K>>
            + Dispatch<WpViewport, ()>,
    {
        let role = role.into();
        let scale = SurfaceScale::new(scaling, role.surface(), queue, key);
        Self {
            key,
            target: BufferedSurface::builder()
                .format(Format::Argb8888)
                .slots(slots)
                .scale(scale)
                .build(),
            role,
            logical: Size::default(),
            dirty: true,
            #[cfg(feature = "ui")]
            solid: None,
        }
    }

    /// Use synchronized solid subsurfaces when painting a bounded region.
    /// ```ignore
    /// let view = view.with_solid_backdrop(&protocols, &compositor, 0x66000000, &queue);
    /// ```
    #[cfg(feature = "ui")]
    pub fn with_solid_backdrop<D>(
        mut self,
        protocols: &SolidProtocols,
        compositor: &wayland_client::protocol::wl_compositor::WlCompositor,
        color: u32,
        queue: &QueueHandle<D>,
    ) -> Self
    where
        D: Dispatch<WlBuffer, ()>
            + Dispatch<wayland_client::protocol::wl_region::WlRegion, ()>
            + Dispatch<wayland_client::protocol::wl_subsurface::WlSubsurface, ()>
            + Dispatch<WlSurface, ()>
            + Dispatch<WpViewport, ()>
            + 'static,
    {
        let surface = self.role.surface();
        self.solid = protocols.create(compositor, surface, color, queue);

        if self.solid.is_some()
            && let Some(viewport) = protocols.viewporter()
            && let Some(scale) = self.target.surface_scale_mut()
        {
            scale.enable_viewport(surface, viewport, queue);
        }

        self
    }

    pub fn hit(&self, surface: &WlSurface) -> Option<K> {
        (self.role.surface() == surface).then_some(self.key)
    }

    pub fn surface(&self) -> &WlSurface {
        self.role.surface()
    }

    /// Content needs painting and has received a nonempty configure.
    pub fn pending(&self) -> bool {
        self.dirty && !self.logical.is_empty()
    }

    pub fn available(&self) -> bool {
        #[cfg(feature = "ui")]
        if self.solid.as_ref().is_some_and(SolidOverlay::available) {
            return true;
        }

        self.target.available()
    }

    pub fn configure(&mut self, size: Size) {
        if self.logical != size {
            self.logical = size;
            self.invalidate();
        }
    }

    #[cfg(feature = "ui")]
    pub(crate) fn ceil_buffer(&mut self) {
        if let Some(scale) = self.target.surface_scale_mut() {
            scale.ceil_buffer();
        }
    }

    pub fn set_fallback(&mut self, scale: Scale) {
        let before = self.target.scale();
        self.target.set_fallback(scale);

        if self.target.scale() != before {
            self.invalidate();
        }
    }

    pub fn size(&self) -> Size {
        self.logical
    }

    pub fn scale(&self) -> Scale {
        self.target.scale()
    }

    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Retry after release if all slots are busy. The closure receives physical pixels.
    pub fn paint<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        draw: impl FnOnce(Size, &mut OutputMemory),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        self.paint_slot(shm, queue, |size, memory, backdrop| {
            *backdrop = None;
            draw(size, memory);
        })
    }

    #[cfg(feature = "ui")]
    pub(crate) fn region_surface(&self, backdrop: RegionBackdrop) -> (&WlSurface, (i32, i32)) {
        if let Some(solid) = self
            .solid
            .as_ref()
            .filter(|solid| solid.supports(self.logical, self.scale(), backdrop))
        {
            return (
                solid.content_surface(),
                (backdrop.region.x, backdrop.region.y),
            );
        }

        (self.surface(), (0, 0))
    }

    /// Paint a logical region over a uniform premultiplied backdrop.
    /// A slot with the same region and backdrop only needs its content rewritten.
    ///
    /// ```ignore
    /// let backdrop = RegionBackdrop { region: bounds, color: 0x66000000 };
    /// view.paint_region(shm, queue, &mut canvas, backdrop, |pixels| {
    ///     pixels.fill(0xffffffff);
    /// })?;
    /// ```
    #[cfg(feature = "ui")]
    pub fn paint_region<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        canvas: &mut PixelCanvas,
        mut backdrop: RegionBackdrop,
        draw: impl FnOnce(&mut [u32]),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        if !self.pending() {
            return Ok(false);
        }

        let scale = self.scale();

        if let Some(solid) = self
            .solid
            .as_mut()
            .filter(|solid| solid.supports(self.logical, scale, backdrop))
        {
            if !solid.paint(
                (self.logical, backdrop.region),
                scale,
                shm,
                queue,
                |size, memory| {
                    canvas.fill_region(size.area(), backdrop.color);
                    draw(&mut canvas.0);
                    memory.copy_pixels(0, &canvas.0);
                },
            )? {
                return Ok(false);
            }

            let surface = self.role.surface();
            solid.commit(surface, self.logical, backdrop.region, || {
                if let Some(scale) = self.target.surface_scale_mut() {
                    scale.place(surface, self.logical);
                }
            });
            self.dirty = false;
            return Ok(true);
        }

        backdrop.region = backdrop.region.scaled(scale);
        self.paint_slot(shm, queue, |size, memory, previous| {
            let fill_surroundings = *previous != Some(backdrop);
            canvas.write_region(size, memory, backdrop, fill_surroundings, draw);
            *previous = Some(backdrop);
        })
    }

    fn paint_slot<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        draw: impl FnOnce(Size, &mut OutputMemory, &mut Option<RegionBackdrop>),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<WlCallback, FrameTicket>
            + 'static,
    {
        if !self.pending() {
            return Ok(false);
        }

        let Some(mut slot) = self
            .target
            .acquire(self.role.surface(), self.logical, shm, queue)?
        else {
            return Ok(false);
        };
        let size = slot.size();
        let (memory, backdrop) = slot.pixels();
        draw(size, memory, backdrop);

        #[cfg(feature = "ui")]
        if let Some(solid) = &mut self.solid {
            solid.detach();
        }

        slot.present(SurfaceDamage::Full);
        self.dirty = false;
        Ok(true)
    }
}
