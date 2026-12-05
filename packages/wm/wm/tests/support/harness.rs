//! Shared compositor test harness: connect, bind globals, shm files and
//! solid-color buffers. Every flow client builds on these instead of
//! repeating the setup.
use std::{fs::File, io, os::fd::AsFd, os::unix::fs::FileExt};

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{wl_buffer, wl_registry, wl_shm, wl_shm_pool},
};

/// A connection to the compositor in `WAYLAND_DISPLAY` with its registry.
pub struct Connected<S> {
    pub connection: Connection,
    pub globals: GlobalList,
    pub queue: EventQueue<S>,
}

/// Connect to the compositor and read its globals.
///
/// ```ignore
/// let Connected { globals, queue, .. } = harness::connect::<State>()?;
/// let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(&queue.handle(), 1..=4, ())?;
/// ```
pub fn connect<S>() -> Result<Connected<S>, Box<dyn std::error::Error>>
where
    S: Dispatch<wl_registry::WlRegistry, GlobalListContents> + 'static,
{
    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<S>(&connection)?;

    Ok(Connected {
        connection,
        globals,
        queue,
    })
}

/// A zero-filled anonymous file of `len` bytes, ready for `wl_shm.create_pool`.
///
/// ```ignore
/// let file = harness::shm_file(320 * 240 * 4)?;
/// let pool = shm.create_pool(file.as_fd(), 320 * 240 * 4, handle, ());
/// ```
pub fn shm_file(len: usize) -> io::Result<File> {
    let file = stilra_sys::memory::anonymous_file()?;
    file.set_len(len as u64)?;

    Ok(file)
}

/// Bind `wl_shm` and make a `width` x `height` buffer filled with `pixel`.
///
/// The pool is destroyed at once; the buffer keeps the memory alive. The
/// returned file is the buffer's backing store.
///
/// ```ignore
/// let format = wl_shm::Format::Xrgb8888;
/// let (buffer, _file) = harness::solid_buffer(&globals, handle, 1, 1, format, 0xff00_00ff)?;
/// surface.attach(Some(&buffer), 0, 0);
/// ```
pub fn solid_buffer<D>(
    globals: &GlobalList,
    handle: &QueueHandle<D>,
    width: u32,
    height: u32,
    format: wl_shm::Format,
    pixel: u32,
) -> Result<(wl_buffer::WlBuffer, File), Box<dyn std::error::Error>>
where
    D: Dispatch<wl_shm::WlShm, ()>
        + Dispatch<wl_shm_pool::WlShmPool, ()>
        + Dispatch<wl_buffer::WlBuffer, ()>
        + 'static,
{
    let stride = width as usize * 4;
    let len = stride * height as usize;
    let file = shm_file(len)?;

    if pixel != 0 {
        file.write_all_at(&pixel.to_le_bytes().repeat(len / 4), 0)?;
    }

    let shm: wl_shm::WlShm = globals.bind(handle, 1..=1, ())?;
    let pool = shm.create_pool(file.as_fd(), len as i32, handle, ());
    let buffer = pool.create_buffer(
        0,
        width as i32,
        height as i32,
        stride as i32,
        format,
        handle,
        (),
    );
    pool.destroy();

    Ok((buffer, file))
}
