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

use crate::{BufferData, Error, FrameClock, FrameTicket, Scale, Size, SlotRing, SurfaceScale};

const DAMAGE_BUFFER_VERSION: u32 = 4;
const BUFFER_SCALE_VERSION: u32 = 3;

/// Damage submitted with a frame. Buffer rectangles must lie within the lease.
///
/// ```text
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
/// ```text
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
            integer_scale: None,
            ring: SlotRing::new(self.format).with_slots(self.slots),
            clock: None,
            input: InputRepaint::Idle,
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
    integer_scale: Option<i32>,
    ring: SlotRing<T>,
    clock: Option<FrameClock>,
    input: InputRepaint,
}

// One opportunity per outstanding callback, independent of how often
// the compositor releases buffers (including while the window is hidden).
#[derive(Clone, Copy, PartialEq, Eq)]
enum InputRepaint {
    Idle,
    Requested,
    Submitted,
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
        self.scaling.as_ref().map_or_else(
            || Scale::from_integer(self.integer_scale.unwrap_or(1)),
            SurfaceScale::scale,
        )
    }

    /// Scale a surface whose integer scale is selected by the caller.
    pub fn set_integer_scale(&mut self, scale: i32) {
        self.integer_scale = Some(scale.max(1));
    }

    pub fn set_fallback(&self, scale: Scale) {
        if let Some(scaling) = &self.scaling {
            scaling.set_fallback(scale);
        }
    }

    /// Access the role's scale before attaching an externally managed buffer.
    pub fn surface_scale_mut(&mut self) -> Option<&mut SurfaceScale> {
        self.scaling.as_mut()
    }

    pub fn physical(&self, logical: Size) -> Size {
        self.scaling.as_ref().map_or_else(
            || logical.scaled(self.integer_scale.unwrap_or(1) as u32),
            |scale| scale.physical(logical),
        )
    }

    /// Whether a paced frame can start. Unpaced repaints can acquire while
    /// a callback is pending.
    pub fn ready(&self) -> bool {
        self.clock.as_ref().is_none_or(FrameClock::ready)
    }

    /// Allow one dirty repaint for a discrete input while waiting for a frame.
    /// Keep the request through backpressure until the newest state commits.
    pub fn request_input_repaint(&mut self) {
        if self.input == InputRepaint::Idle && !self.ready() {
            self.input = InputRepaint::Requested;
        }
    }

    /// Like [`ready`](Self::ready), also allowing an input repaint with an
    /// already released, matching buffer. This never signals frame completion.
    pub fn can_repaint(&self, logical: Size) -> bool {
        self.ready()
            || (self.input == InputRepaint::Requested
                && self.ring.released(self.physical(logical)).is_some())
    }

    /// Whether an existing slot is released or the ring has room for another.
    pub fn available(&self) -> bool {
        self.ring.available()
    }

    pub fn reset(&mut self) {
        self.ring.clear();
        self.input = InputRepaint::Idle;

        if let Some(clock) = &mut self.clock {
            clock.reset();
        }
    }

    /// Drop client mappings for a final frame that remains on screen.
    pub fn free_memory(&mut self) {
        self.ring.free_memory();
    }

    /// Drop idle mappings while keeping space to resume when all are idle.
    pub fn trim_released(&mut self) {
        self.ring.trim_released();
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
        self.acquire_away_from(surface, logical, shm, queue, |_| false)
    }

    /// Prefer a slot other than one matching `avoid`, while allowing reuse if busy.
    pub fn acquire_away_from<'a, D>(
        &'a mut self,
        surface: &'a WlSurface,
        logical: Size,
        shm: &WlShm,
        queue: &'a QueueHandle<D>,
        avoid: impl Fn(&T) -> bool,
    ) -> Result<Option<BufferedFrame<'a, T, D>>, Error>
    where
        D: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, Arc<BufferData>> + 'static,
    {
        let size = self.physical(logical);
        // An early paint must not grow the ring, even if the preferred
        // alternative to the released slot would be a fresh buffer.
        let index = if self.input == InputRepaint::Requested && !self.ready() {
            self.ring.released(size)
        } else {
            self.ring.acquire_away_from(shm, queue, size, avoid)?
        };
        let Some(index) = index else {
            return Ok(None);
        };

        Ok(Some(BufferedFrame {
            ring: &mut self.ring,
            index,
            size,
            surface,
            logical,
            queue,
            scaling: self.scaling.as_ref(),
            integer_scale: self.integer_scale,
            clock: &mut self.clock,
            input: &mut self.input,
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
    ring: &'a mut SlotRing<T>,
    index: usize,
    size: Size,
    surface: &'a WlSurface,
    logical: Size,
    queue: &'a QueueHandle<D>,
    scaling: Option<&'a SurfaceScale>,
    integer_scale: Option<i32>,
    clock: &'a mut Option<FrameClock>,
    input: &'a mut InputRepaint,
}

impl<T, D: Dispatch<WlCallback, FrameTicket> + 'static> BufferedFrame<'_, T, D> {
    pub fn size(&self) -> Size {
        self.size
    }

    /// Pixels and per-slot paint history.
    pub fn pixels(&mut self) -> (&mut OutputMemory, &mut T) {
        self.ring.slot(self.index).split()
    }

    /// Borrows the acquired slot and a same-size source identified by its history.
    pub fn copy_from<R>(
        &mut self,
        source: impl Fn(&T) -> bool,
        copy: impl FnOnce(&mut OutputMemory, &mut T, &OutputMemory, &T) -> R,
    ) -> Option<R> {
        let (target, source) = self.ring.pair(self.index, source)?;
        let (pixels, history) = target.split();
        Some(copy(pixels, history, source.pixels(), &source.data))
    }

    /// Update paint history on the acquired slot and every other slot.
    pub fn update_history(&mut self, update: impl FnMut(&mut T)) {
        self.ring.update_history(update);
    }

    pub fn slot_count(&self) -> usize {
        self.ring.slots().len()
    }

    /// Upload pixels starting at the first pixel of the buffer.
    pub fn write_pixels(&mut self, pixels: &[u32]) {
        self.pixels().0.copy_pixels(0, pixels);
    }

    /// Copy at most one row's worth of pixels, starting at its left edge.
    pub fn write_row(&mut self, row: usize, pixels: &[u32]) {
        let size = self.size();
        let width = size.width as usize;
        assert!(row < size.height as usize && pixels.len() <= width);
        self.pixels().0.copy_pixels(row * width, pixels);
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
        self.commit([damage], paced, before_commit);
    }

    /// Submit each changed region with one paced commit. Older surfaces receive
    /// conservative logical damage for each physical buffer rectangle.
    pub fn present_regions(self, regions: impl IntoIterator<Item = SurfaceDamage>) {
        self.commit(regions, true, |_| {});
    }

    fn commit(
        self,
        regions: impl IntoIterator<Item = SurfaceDamage>,
        paced: bool,
        before_commit: impl FnOnce(&WlSurface),
    ) {
        if let Some(scale) = self.scaling {
            scale.place(self.surface, self.logical);
        } else if let Some(scale) = self.integer_scale
            && self.surface.version() >= BUFFER_SCALE_VERSION
        {
            self.surface.set_buffer_scale(scale);
        }

        self.ring.slot(self.index).attach(self.surface);
        for damage in regions {
            self.damage(damage);
        }

        let waiting = self.clock.as_ref().is_some_and(|clock| !clock.ready());
        if paced && !waiting {
            self.clock
                .get_or_insert_with(FrameClock::new)
                .request(self.surface, self.queue);
        }

        before_commit(self.surface);
        self.surface.commit();
        *self.input = if waiting {
            InputRepaint::Submitted
        } else {
            InputRepaint::Idle
        };
    }

    /// Queue another damage region for this surface's next commit. Use inside a
    /// drawing callback that will present the frame, as dropping the frame
    /// cannot retract Wayland requests already sent.
    pub fn damage(&self, damage: SurfaceDamage) {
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
                let scale = self.scaling.map_or_else(
                    || Scale::from_integer(self.integer_scale.unwrap_or(1)),
                    SurfaceScale::scale,
                );
                let left = (scale.logical_ceil(x) - 1).max(0);
                let top = (scale.logical_ceil(y) - 1).max(0);
                let right = scale.logical_ceil(x + width);
                let bottom = scale.logical_ceil(y + height);
                self.surface.damage(left, top, right - left, bottom - top);
            }
        }
    }
}

#[cfg(test)]
mod tests;
