use std::{marker::PhantomData, sync::Arc};

use stilra_sys::memory::OutputMemory;
use wayland_client::{
    Dispatch, Proxy, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_callback::WlCallback,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};

use crate::{
    BufferData, Error, FrameClock, FrameTicket, Scale, Size, Slot, SlotRing, SurfaceScale,
};

const DAMAGE_BUFFER_VERSION: u32 = 4;

/// Damage submitted with a frame. Buffer rectangles must lie within the lease.
///
/// ```
/// use stilra_wlclient::SurfaceDamage;
///
/// let damage = SurfaceDamage::Buffer { x: 0, y: 0, width: 10, height: 20 };
/// assert!(matches!(damage, SurfaceDamage::Buffer { width: 10, .. }));
/// ```
#[derive(Clone, Copy, Default)]
pub enum SurfaceDamage {
    /// Damage the whole surface in logical coordinates.
    #[default]
    Full,
    None,
    /// Physical pixel coordinates, converted conservatively for older surfaces.
    Buffer {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
}

/// Defaults to two XRGB8888 slots at scale one.
///
/// ```
/// use stilra_wlclient::BufferedSurface;
///
/// let target = BufferedSurface::<()>::builder().slots(1).build();
/// assert!(target.ready());
/// ```
pub struct BufferedSurfaceBuilder<T> {
    format: Format,
    slots: usize,
    scale: Option<SurfaceScale>,
    data: PhantomData<T>,
}

impl<T: Default> BufferedSurfaceBuilder<T> {
    pub fn format(mut self, format: Format) -> Self {
        self.format = format;
        self
    }

    pub fn slots(mut self, count: usize) -> Self {
        self.slots = count;
        self
    }

    pub fn scale(mut self, scale: SurfaceScale) -> Self {
        self.scale = Some(scale);
        self
    }

    pub fn build(self) -> BufferedSurface<T> {
        BufferedSurface {
            scaling: self.scale,
            ring: SlotRing::new(self.format).with_slots(self.slots),
            clock: None,
        }
    }
}

/// Presentation state for one role-owned surface.
///
/// The role owner acknowledges configure before acquiring a lease. Call
/// [`reset`](Self::reset) when changing the content generation. Buffer release
/// permits reuse independently of the compositor's frame pacing callback.
///
/// ```no_run
/// use stilra_wlclient::{BufferedSurface, Size, SurfaceDamage};
/// use stilra_wlclient::wayland_client::{
///     QueueHandle, protocol::{wl_shm::WlShm, wl_surface::WlSurface},
/// };
/// struct App;
/// stilra_wlclient::delegate_core!(App);
///
/// # fn draw(
/// #     surface: &WlSurface, shm: &WlShm, queue: &QueueHandle<App>,
/// # ) -> Result<(), stilra_wlclient::Error> {
/// let mut target = BufferedSurface::<()>::builder().build();
/// let size = Size::new(1, 1);
///
/// if let Some(mut frame) = target.acquire(surface, size, shm, queue)? {
///     frame.write_row(0, &[0xff00_0000]);
///     frame.present(SurfaceDamage::Full);
/// }
/// # Ok(())
/// # }
/// ```
pub struct BufferedSurface<T = ()> {
    scaling: Option<SurfaceScale>,
    ring: SlotRing<T>,
    clock: Option<FrameClock>,
}

impl<T: Default> BufferedSurface<T> {
    pub fn builder() -> BufferedSurfaceBuilder<T> {
        BufferedSurfaceBuilder {
            format: Format::Xrgb8888,
            slots: 2,
            scale: None,
            data: PhantomData,
        }
    }

    pub fn scale(&self) -> Scale {
        self.scaling
            .as_ref()
            .map_or(Scale::ONE, SurfaceScale::scale)
    }

    pub fn set_fallback(&self, scale: Scale) {
        if let Some(scaling) = &self.scaling {
            scaling.set_fallback(scale);
        }
    }

    pub fn physical(&self, logical: Size) -> Size {
        self.scaling
            .as_ref()
            .map_or(logical, |scale| scale.physical(logical))
    }

    /// Whether a paced frame can start. Unpaced repaints can acquire while
    /// a callback is pending.
    pub fn ready(&self) -> bool {
        self.clock.as_ref().is_none_or(FrameClock::ready)
    }

    pub fn reset(&mut self) {
        self.ring.clear();

        if let Some(clock) = &mut self.clock {
            clock.reset();
        }
    }

    /// Drop client mappings for a final frame that remains on screen.
    pub fn free_memory(&mut self) {
        self.ring.free_memory();
    }

    /// Borrow a released buffer, or return `None` if all slots are held.
    pub fn acquire<'a, D>(
        &'a mut self,
        surface: &'a WlSurface,
        logical: Size,
        shm: &WlShm,
        queue: &'a QueueHandle<D>,
    ) -> Result<Option<BufferedFrame<'a, T, D>>, Error>
    where
        D: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, Arc<BufferData>> + 'static,
    {
        let size = self.physical(logical);
        let Some(slot) = self.ring.acquire(shm, queue, size)? else {
            return Ok(None);
        };

        Ok(Some(BufferedFrame {
            slot,
            surface,
            logical,
            queue,
            scaling: self.scaling.as_ref(),
            clock: &mut self.clock,
        }))
    }
}

/// Exclusive access to a released slot. Dropping the lease leaves it available.
/// Presenting consumes the lease and holds the slot until compositor release.
///
/// ```
/// use stilra_wlclient::{BufferedFrame, SurfaceDamage};
/// struct App;
/// stilra_wlclient::delegate_core!(App);
///
/// fn draw(mut frame: BufferedFrame<'_, (), App>) {
///     frame.write_row(0, &[0xff00_0000]);
///     frame.present(SurfaceDamage::Full);
/// }
/// ```
pub struct BufferedFrame<'a, T, D> {
    slot: &'a mut Slot<T>,
    surface: &'a WlSurface,
    logical: Size,
    queue: &'a QueueHandle<D>,
    scaling: Option<&'a SurfaceScale>,
    clock: &'a mut Option<FrameClock>,
}

impl<T, D: Dispatch<WlCallback, FrameTicket> + 'static> BufferedFrame<'_, T, D> {
    pub fn size(&self) -> Size {
        self.slot.size()
    }

    /// Pixels and per-slot paint history.
    pub fn pixels(&mut self) -> (&mut OutputMemory, &mut T) {
        self.slot.split()
    }

    /// Copy at most one row's worth of pixels, starting at its left edge.
    pub fn write_row(&mut self, row: usize, pixels: &[u32]) {
        let size = self.size();
        let width = size.width as usize;
        assert!(row < size.height as usize && pixels.len() <= width);
        self.slot.memory().copy_pixels(row * width, pixels);
    }

    pub fn present(self, damage: SurfaceDamage) {
        self.present_with(damage, false, |_| {});
    }

    /// Optionally pace the next frame and issue app-specific requests before commit.
    pub fn present_with(
        self,
        damage: SurfaceDamage,
        paced: bool,
        before_commit: impl FnOnce(&WlSurface),
    ) {
        if let Some(scale) = self.scaling {
            scale.place(self.surface, self.logical);
        }

        self.slot.attach(self.surface);
        self.damage(damage);

        if paced {
            self.clock
                .get_or_insert_with(FrameClock::new)
                .request(self.surface, self.queue);
        }

        before_commit(self.surface);
        self.surface.commit();
    }

    fn damage(&self, damage: SurfaceDamage) {
        match damage {
            SurfaceDamage::Full => {
                self.surface
                    .damage(0, 0, self.logical.width as i32, self.logical.height as i32)
            }
            SurfaceDamage::None => (),
            SurfaceDamage::Buffer {
                x,
                y,
                width,
                height,
            } if self.surface.version() >= DAMAGE_BUFFER_VERSION => {
                self.surface.damage_buffer(x, y, width, height);
            }
            SurfaceDamage::Buffer {
                x,
                y,
                width,
                height,
            } => {
                let scale = self.scaling.map_or(Scale::ONE, SurfaceScale::scale);
                let left = (scale.logical_ceil(x) - 1).max(0);
                let top = (scale.logical_ceil(y) - 1).max(0);
                let right = scale.logical_ceil(x + width);
                let bottom = scale.logical_ceil(y + height);
                self.surface.damage(left, top, right - left, bottom - top);
            }
        }
    }
}
