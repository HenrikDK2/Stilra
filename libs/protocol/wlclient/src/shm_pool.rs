use std::{io, os::fd::AsFd};

use stilra_sys::memory::OutputMemory;
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};

/// A Wayland SHM pool that sends its destroy request on drop. Buffers
/// created from it retain their backing storage on the server.
///
/// ```ignore
/// let (mut pixels, pool) = ShmPool::mapped(&shm, &queue, 640 * 480 * 4)?;
/// pixels.fill_pixels(0, 640 * 480, 0xff00_0000);
/// let buffer = pool.packed_buffer((640, 480), Format::Xrgb8888, ());
/// drop(pool);
/// ```
pub struct ShmPool<'a, D> {
    pool: WlShmPool,
    queue: &'a QueueHandle<D>,
}

impl<'a, D: Dispatch<WlShmPool, ()> + 'static> ShmPool<'a, D> {
    /// Import existing backing storage. The descriptor must refer to a
    /// Wayland-compatible SHM file of at least `bytes` bytes.
    pub fn from_file(shm: &WlShm, queue: &'a QueueHandle<D>, file: &impl AsFd, bytes: i32) -> Self {
        Self {
            pool: shm.create_pool(file.as_fd(), bytes, queue, ()),
            queue,
        }
    }

    /// Allocate and map backing storage for direct painting.
    pub fn mapped(
        shm: &WlShm,
        queue: &'a QueueHandle<D>,
        bytes: usize,
    ) -> io::Result<(OutputMemory, Self)> {
        let pool_size = i32::try_from(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let (memory, file) = OutputMemory::wayland_pool(bytes)?;

        Ok((memory, Self::from_file(shm, queue, &file, pool_size)))
    }

    /// Create a tightly packed 32-bit buffer at the start of the pool.
    pub fn packed_buffer<T: Send + Sync + 'static>(
        &self,
        size: (i32, i32),
        format: Format,
        data: T,
    ) -> WlBuffer
    where
        D: Dispatch<WlBuffer, T>,
    {
        self.buffer(0, size, size.0 * 4, format, data)
    }

    /// Create a buffer view with explicit byte offset and row stride.
    pub fn buffer<T: Send + Sync + 'static>(
        &self,
        offset: i32,
        (width, height): (i32, i32),
        stride: i32,
        format: Format,
        data: T,
    ) -> WlBuffer
    where
        D: Dispatch<WlBuffer, T>,
    {
        self.pool
            .create_buffer(offset, width, height, stride, format, self.queue, data)
    }
}

impl<D> Drop for ShmPool<'_, D> {
    fn drop(&mut self) {
        self.pool.destroy();
    }
}
