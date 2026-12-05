//! Keyed input routing and buffered presentation for transient views.
use crate::{OutputMemory, wl::*};
use std::sync::Arc;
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
    target: BufferedSurface,
    role: ViewRole,
    logical: Size,
    dirty: bool,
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
        }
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
        self.target.available()
    }

    pub fn configure(&mut self, size: Size) {
        if self.logical != size {
            self.logical = size;
            self.invalidate();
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
        if !self.pending() {
            return Ok(false);
        }

        let Some(mut slot) = self
            .target
            .acquire(self.role.surface(), self.logical, shm, queue)?
        else {
            return Ok(false);
        };
        draw(slot.size(), slot.pixels().0);
        slot.present(SurfaceDamage::Full);
        self.dirty = false;
        Ok(true)
    }
}
