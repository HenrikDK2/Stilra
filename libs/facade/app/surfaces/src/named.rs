//! Keyed input routing and buffered presentation for transient views.
use crate::{OutputMemory, wl::*};
#[cfg(feature = "ui")]
use crate::{SolidProtocols, solid_overlay::SolidOverlay};
use std::sync::Arc;
#[cfg(feature = "ui")]
use stilra_ui::{Damage, Rect};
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

#[cfg(feature = "ui")]
mod bands;
#[cfg(feature = "ui")]
mod damage;
#[cfg(feature = "ui")]
mod region;
#[cfg(feature = "ui")]
pub use bands::Band;
#[cfg(feature = "ui")]
pub use damage::buffer_damage;
#[cfg(feature = "ui")]
pub(crate) use damage::present_local_damage;

/// A role accepted by a named view. Pass the role directly to `new`.
pub enum ViewRole {
    Layer(LayerSurface),
    Popup(Popup),
    Window(Window),
}

impl From<Window> for ViewRole {
    fn from(role: Window) -> Self {
        Self::Window(role)
    }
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
            Self::Window(role) => role.surface(),
        }
    }
}

/// One scaled surface. Its key routes seat and configure events.
///
/// ```ignore
/// let mut picker = NamedView::new(Kind::Picker, layer, &scaling, &queue);
/// let target = picker.hit(pointer_surface);
/// ```
pub struct NamedView<K> {
    key: K,
    #[cfg(feature = "ui")]
    solid: Option<SolidOverlay>,
    target: BufferedSurface<Shown>,
    role: ViewRole,
    logical: Size,
    dirty: bool,
    #[cfg(feature = "ui")]
    damage: Option<Damage>,
}

#[cfg(feature = "ui")]
#[derive(Clone, Copy, PartialEq, Eq)]
/// The logical content bounds and uniform premultiplied ARGB surrounding them.
///
/// ```
/// use stilra_app_surfaces::{RegionBackdrop, ui::Rect};
/// let backdrop = RegionBackdrop { region: Rect::new(10, 10, 40, 40), color: 0x66000000 };
/// ```
pub struct RegionBackdrop {
    pub region: Rect,
    pub color: u32,
}

/// What one buffer of a view holds.
#[derive(Default)]
struct Shown {
    /// Surroundings of the bounded region painted last.
    #[cfg(feature = "ui")]
    backdrop: Option<RegionBackdrop>,
    /// Parts that changed since the buffer was painted; `None` before it was, by bands.
    #[cfg(feature = "ui")]
    stale: Option<stilra_ui::Damage>,
}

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
            damage: None,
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

    /// The layer-shell role, when this view has one.
    pub fn layer(&self) -> Option<&LayerSurface> {
        match &self.role {
            ViewRole::Layer(layer) => Some(layer),
            _ => None,
        }
    }

    #[cfg(feature = "ui")]
    pub fn window(&self) -> Option<&Window> {
        match &self.role {
            ViewRole::Window(window) => Some(window),
            _ => None,
        }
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
        if self.logical != size || matches!(self.role, ViewRole::Layer(_)) {
            self.logical = size;
            self.invalidate();
        }
    }

    #[cfg(feature = "ui")]
    pub fn ceil_buffer(&mut self) {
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

        #[cfg(feature = "ui")]
        {
            self.damage = None;
        }
    }

    #[cfg(feature = "ui")]
    pub fn invalidate_rect(&mut self, rect: Rect) {
        if rect.is_empty() {
            return;
        }

        if !self.dirty {
            let mut damage = Damage::default();
            damage.add(rect);
            self.damage = Some(damage);
        } else if let Some(damage) = &mut self.damage {
            damage.add(rect);
        }

        self.dirty = true;
    }

    #[cfg(feature = "ui")]
    pub fn damage(&self) -> Option<&[Rect]> {
        self.damage.as_ref().map(Damage::rects)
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
        self.paint_slot(shm, queue, |size, memory, shown| {
            *shown = Shown::default();
            draw(size, memory);
        })
    }

    fn paint_slot<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        draw: impl FnOnce(Size, &mut OutputMemory, &mut Shown),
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

        #[cfg(feature = "ui")]
        let scale = self.scale();
        let Some(mut slot) = self
            .target
            .acquire(self.role.surface(), self.logical, shm, queue)?
        else {
            return Ok(false);
        };
        let size = slot.size();
        #[cfg(feature = "ui")]
        slot.update_history(|shown| shown.change(self.damage, self.logical));
        let (memory, shown) = slot.pixels();
        draw(size, memory, shown);

        #[cfg(feature = "ui")]
        if let Some(solid) = &mut self.solid {
            solid.detach();
        }

        crate::profiling::first_commit();
        #[cfg(feature = "ui")]
        damage::present_damage(slot, self.damage, self.logical, size, scale);
        #[cfg(not(feature = "ui"))]
        slot.present(SurfaceDamage::Full);

        self.dirty = false;
        #[cfg(feature = "ui")]
        {
            self.damage = None;
        }

        Ok(true)
    }
}
