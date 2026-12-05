//! Shared-memory buffers recycled through compositor release.

use std::{
    os::fd::AsFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_shm::{self, Format, WlShm},
        wl_shm_pool::{self, WlShmPool},
        wl_surface::WlSurface,
    },
};

use stilra_sys::memory::OutputMemory;

use crate::{Error, Size};

/// Bytes per pixel of the 32-bit formats a ring supports.
const BYTES_PER_PIXEL: usize = 4;

/// Slots per ring by default: one on screen, one being drawn.
const DEFAULT_SLOTS: usize = 2;

/// Release state shared by a slot and its `wl_buffer`'s event handler.
///
/// User data of every ring buffer; allocated once per buffer. Named only
/// by `delegate_core!`.
#[doc(hidden)]
#[derive(Default)]
pub struct BufferData {
    /// The compositor holds the buffer until it sends release.
    busy: AtomicBool,
    /// The ring dropped the slot while busy; release destroys the buffer.
    retired: AtomicBool,
}

/// One `wl_buffer` with its writable mapping and app data `T`.
///
/// ```no_run
/// # use stilra_wlclient::{Size, SlotRing, Source};
/// # use stilra_wlclient::wayland_client::protocol::wl_shm::Format;
/// # struct App;
/// # stilra_wlclient::delegate_core!(App);
/// # stilra_wlclient::delegate_registry!(App);
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// # let (source, globals) = Source::<App>::connect()?;
/// # let queue = source.handle();
/// # let shm = globals.bind(&queue, 1)?;
/// # use stilra_wlclient::wayland_client::protocol::wl_compositor::WlCompositor;
/// # let compositor: WlCompositor = globals.bind(&queue, 4)?;
/// # let surface = compositor.create_surface(&queue, ());
/// // `T` keeps per-buffer progress, here the rows already drawn.
/// let mut ring = SlotRing::<usize>::new(Format::Argb8888);
///
/// if let Some(slot) = ring.acquire(&shm, &queue, Size::new(64, 64))? {
///     let (memory, rows) = slot.split();
///     memory.copy_pixels(*rows * 64, &[0; 64]);
///     *rows += 1;
///     slot.attach(&surface);
///     surface.damage_buffer(0, 0, 64, 64);
///     surface.commit();
/// }
/// # Ok(())
/// # }
/// ```
pub struct Slot<T> {
    buffer: WlBuffer,
    memory: OutputMemory,
    state: Arc<BufferData>,
    size: Size,
    /// App data kept with this buffer; `T::default()` for a new buffer.
    pub data: T,
}

impl<T> Slot<T> {
    pub(crate) fn pixels(&self) -> &OutputMemory {
        &self.memory
    }

    /// Writable pixels, laid out in rows of `size().width`.
    pub fn memory(&mut self) -> &mut OutputMemory {
        &mut self.memory
    }

    /// Pixels and app data together, for drawing that updates both.
    pub fn split(&mut self) -> (&mut OutputMemory, &mut T) {
        (&mut self.memory, &mut self.data)
    }

    pub fn buffer(&self) -> &WlBuffer {
        &self.buffer
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Attach at (0, 0) to `surface` and mark busy until the compositor releases it.
    ///
    /// The caller still damages and commits the surface.
    pub fn attach(&mut self, surface: &WlSurface) {
        surface.attach(Some(&self.buffer), 0, 0);
        self.state.busy.store(true, Ordering::Relaxed);
    }

    fn busy(&self) -> bool {
        self.state.busy.load(Ordering::Relaxed)
    }
}

impl<T> Drop for Slot<T> {
    fn drop(&mut self) {
        if !self.state.retired.load(Ordering::Relaxed) {
            self.buffer.destroy();
        }
    }
}

/// A fixed number of shared-memory buffers in one 32-bit format.
///
/// [`acquire`](Self::acquire) returns a buffer the compositor released,
/// creating one only while under the slot count. Buffers are created once
/// per size: an unchanged size never reallocates, and a new size replaces
/// old buffers as the compositor releases them.
///
/// ```no_run
/// # use stilra_wlclient::{Size, SlotRing, Source};
/// # use stilra_wlclient::wayland_client::protocol::wl_shm::Format;
/// # struct App;
/// # stilra_wlclient::delegate_core!(App);
/// # stilra_wlclient::delegate_registry!(App);
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// # let (source, globals) = Source::<App>::connect()?;
/// # let queue = source.handle();
/// # let shm = globals.bind(&queue, 1)?;
/// let mut ring = SlotRing::<()>::new(Format::Xrgb8888).with_slots(3);
///
/// match ring.acquire(&shm, &queue, Size::new(1920, 1080))? {
///     Some(slot) => { /* draw, attach, commit */ }
///     None => { /* every buffer is on screen: draw after a release */ }
/// }
///
/// // The image is final: drop mappings, keep what the compositor shows.
/// ring.free_memory();
/// # Ok(())
/// # }
/// ```
pub struct SlotRing<T = ()> {
    slots: Vec<Slot<T>>,
    capacity: usize,
    format: Format,
}

impl<T: Default> SlotRing<T> {
    /// Two slots in `format`, which must be `Argb8888` or `Xrgb8888`.
    pub fn new(format: Format) -> Self {
        assert!(
            matches!(format, Format::Argb8888 | Format::Xrgb8888),
            "SlotRing supports 32-bit Argb8888 and Xrgb8888 only"
        );

        Self {
            slots: Vec::new(),
            capacity: DEFAULT_SLOTS,
            format,
        }
    }

    /// Keep up to `count` buffers (at least one).
    pub fn with_slots(mut self, count: usize) -> Self {
        self.capacity = count.max(1);

        self
    }

    /// A released buffer of `size`, or `None` while every slot is busy.
    ///
    /// Buffers of another size are destroyed once released; until then
    /// they count against the slot limit.
    pub fn acquire<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        size: Size,
    ) -> Result<Option<&mut Slot<T>>, Error>
    where
        D: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, Arc<BufferData>> + 'static,
    {
        Ok(self
            .acquire_index(shm, queue, size)?
            .map(|index| self.slot(index)))
    }

    pub(crate) fn acquire_index<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        size: Size,
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, Arc<BufferData>> + 'static,
    {
        self.acquire_away_from(shm, queue, size, |_| false)
    }

    pub(crate) fn acquire_away_from<D>(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        size: Size,
        avoid: impl Fn(&T) -> bool,
    ) -> Result<Option<usize>, Error>
    where
        D: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, Arc<BufferData>> + 'static,
    {
        self.slots.retain(|slot| slot.busy() || slot.size == size);

        if let Some(index) = self
            .slots
            .iter()
            .position(|slot| !slot.busy() && !avoid(&slot.data))
        {
            return Ok(Some(index));
        }

        if self.slots.len() >= self.capacity {
            return Ok(self.slots.iter().position(|slot| !slot.busy()));
        }

        let slot = create_slot(shm, queue, size, self.format)?;

        if self.slots.capacity() == 0 {
            self.slots.reserve_exact(self.capacity);
        }

        self.slots.push(slot);

        Ok(Some(self.slots.len() - 1))
    }
}

impl<T> SlotRing<T> {
    pub(crate) fn pair(
        &mut self,
        index: usize,
        other: impl Fn(&T) -> bool,
    ) -> Option<(&mut Slot<T>, &Slot<T>)> {
        let (before, current_and_after) = self.slots.split_at_mut(index);
        let (current, after) = current_and_after.split_first_mut()?;
        let source = before
            .iter()
            .chain(after.iter())
            .find(|slot| slot.size == current.size && other(&slot.data))?;

        Some((current, source))
    }

    pub(crate) fn slot(&mut self, index: usize) -> &mut Slot<T> {
        &mut self.slots[index]
    }

    pub(crate) fn slots(&self) -> &[Slot<T>] {
        &self.slots
    }

    pub(crate) fn available(&self) -> bool {
        self.slots.len() < self.capacity || self.slots.iter().any(|slot| !slot.busy())
    }

    pub(crate) fn update_history(&mut self, mut update: impl FnMut(&mut T)) {
        for slot in &mut self.slots {
            update(&mut slot.data);
        }
    }

    /// Releases spare mappings while retaining the current buffer or one idle slot.
    pub fn trim_released(&mut self) {
        let mut keep_released = self.slots.iter().all(|slot| !slot.busy());
        self.slots
            .retain(|slot| slot.busy() || std::mem::take(&mut keep_released));
    }

    /// Drop every mapping. Released buffers are destroyed now; buffers the
    /// compositor holds are destroyed when it releases them.
    pub fn free_memory(&mut self) {
        for slot in &self.slots {
            if slot.busy() {
                slot.state.retired.store(true, Ordering::Relaxed);
            }
        }

        self.slots.clear();
    }

    /// Destroy every buffer now, including those on screen.
    pub fn clear(&mut self) {
        self.slots.clear();
    }

    /// True when no buffer exists.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// Map a new buffer of `size` and wrap it in a `wl_buffer`.
fn create_slot<T: Default, D>(
    shm: &WlShm,
    queue: &QueueHandle<D>,
    size: Size,
    format: Format,
) -> Result<Slot<T>, Error>
where
    D: Dispatch<WlShmPool, ()> + Dispatch<WlBuffer, Arc<BufferData>> + 'static,
{
    let out_of_range = Error::BufferSize {
        width: size.width,
        height: size.height,
    };

    let stride = (size.width as usize)
        .checked_mul(BYTES_PER_PIXEL)
        .and_then(|stride| i32::try_from(stride).ok());
    let bytes = size
        .area()
        .checked_mul(BYTES_PER_PIXEL)
        .and_then(|bytes| i32::try_from(bytes).ok());

    let (Some(stride), Some(bytes)) = (stride, bytes) else {
        return Err(out_of_range);
    };

    if size.is_empty() {
        return Err(out_of_range);
    }

    let (memory, file) = OutputMemory::wayland_pool(bytes as usize)?;
    let state = Arc::new(BufferData::default());
    let pool = shm.create_pool(file.as_fd(), bytes, queue, ());
    let buffer = pool.create_buffer(
        0,
        size.width as i32,
        size.height as i32,
        stride,
        format,
        queue,
        state.clone(),
    );

    // The buffer keeps the pool's memory; the pool object is not needed again.
    pool.destroy();

    Ok(Slot {
        buffer,
        memory,
        state,
        size,
        data: T::default(),
    })
}

/// Buffer release: mark the slot free, or destroy a retired buffer.
impl<D> Dispatch<WlBuffer, Arc<BufferData>, D> for SlotRing
where
    D: Dispatch<WlBuffer, Arc<BufferData>>,
{
    fn event(
        _: &mut D,
        buffer: &WlBuffer,
        event: wl_buffer::Event,
        state: &Arc<BufferData>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let wl_buffer::Event::Release = event else {
            return;
        };

        state.busy.store(false, Ordering::Relaxed);

        if state.retired.load(Ordering::Relaxed) {
            buffer.destroy();
        }
    }
}

/// Format announcements: the ring uses formats every compositor must support.
impl<D> Dispatch<WlShm, (), D> for SlotRing
where
    D: Dispatch<WlShm, ()>,
{
    fn event(_: &mut D, _: &WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<D>) {}
}

impl<D> Dispatch<WlShmPool, (), D> for SlotRing
where
    D: Dispatch<WlShmPool, ()>,
{
    fn event(
        _: &mut D,
        _: &WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}
