//! Shared compositor test harness: connect, bind globals, shm files and
//! solid-color buffers. Every flow client builds on these instead of
//! repeating the setup.
use std::{fs::File, io, os::unix::fs::FileExt};

use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{wl_buffer, wl_callback, wl_output, wl_registry, wl_shm, wl_shm_pool},
};

/// Text a flow waits for, printed once the compositor has handled everything the
/// client sent before it.
///
/// Printing straight from an event handler lets a flow dump a frame before the
/// compositor handled the commits the client made while reacting to that event.
/// `Announce::after_sync` prints from the `wl_display.sync` reply instead.
///
/// ```ignore
/// impl Dispatch<wl_callback::WlCallback, Announce> for State {
///     fn event(
///         _: &mut Self,
///         _: &wl_callback::WlCallback,
///         _: wl_callback::Event,
///         announce: &Announce,
///         _: &Connection,
///         _: &QueueHandle<Self>,
///     ) {
///         announce.print();
///     }
/// }
///
/// Announce::after_sync(&connection, handle, "entered");
/// ```
pub struct Announce(&'static str);

impl Announce {
    /// Queue `text` to print after the compositor answers a sync request.
    pub fn after_sync<D>(connection: &Connection, handle: &QueueHandle<D>, text: &'static str)
    where
        D: Dispatch<wl_callback::WlCallback, Announce> + 'static,
    {
        connection.display().sync(handle, Announce(text));
    }

    /// Print the text on stderr; call from the `wl_callback` handler.
    pub fn print(&self) {
        eprintln!("{}", self.0);
    }
}

/// Connect to the compositor and read its globals.
///
/// ```ignore
/// let (_connection, globals, queue) = harness::connect::<State>()?;
/// let handle = &queue.handle();
/// let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(handle, 1..=4, ())?;
/// ```
pub fn connect<S>() -> Result<(Connection, GlobalList, EventQueue<S>), Box<dyn std::error::Error>>
where
    S: Dispatch<wl_registry::WlRegistry, GlobalListContents> + 'static,
{
    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<S>(&connection)?;

    Ok((connection, globals, queue))
}

/// Bind the requested output global index (zero-based) for multi-output flows.
pub fn capture_output<S: Dispatch<wl_output::WlOutput, ()> + 'static>(
    globals: &GlobalList,
    handle: &QueueHandle<S>,
) -> Result<wl_output::WlOutput, Box<dyn std::error::Error>> {
    let index =
        std::env::var("WM_TEST_CAPTURE_OUTPUT").map_or(Ok(0usize), |value| value.parse())?;
    let output = globals.contents().with_list(|list| {
        list.iter()
            .filter(|global| global.interface == wl_output::WlOutput::interface().name)
            .nth(index)
            .map(|global| (global.name, global.version.min(4)))
    });
    let (name, version) = output.ok_or("missing capture output")?;

    Ok(globals.registry().bind(name, version, handle, ()))
}

/// A zero-filled anonymous file of `len` bytes, ready for `wl_shm.create_pool`.
///
/// ```ignore
/// let file = harness::shm_file(320 * 240 * 4)?;
/// let pool = stilra_wlclient::ShmPool::from_file(&shm, handle, &file, 320 * 240 * 4);
/// ```
pub fn shm_file(len: usize) -> io::Result<File> {
    let file = stilra_sys::memory::anonymous_file()?;
    file.set_len(len as u64)?;

    Ok(file)
}

/// A `width` x `height` buffer over the start of `file`, rows tightly packed.
///
/// The pool is destroyed at once; the buffer keeps the memory alive.
///
/// ```ignore
/// let file = harness::shm_file(64 * 64 * 4)?;
/// let buffer = harness::file_buffer(&globals, handle, &file, 64, 64, wl_shm::Format::Xrgb8888)?;
/// ```
pub fn file_buffer<D>(
    globals: &GlobalList,
    handle: &QueueHandle<D>,
    file: &File,
    width: u32,
    height: u32,
    format: wl_shm::Format,
) -> Result<wl_buffer::WlBuffer, Box<dyn std::error::Error>>
where
    D: Dispatch<wl_shm::WlShm, ()>
        + Dispatch<wl_shm_pool::WlShmPool, ()>
        + Dispatch<wl_buffer::WlBuffer, ()>
        + 'static,
{
    let shm = globals.bind(handle, 1..=1, ())?;
    packed_buffer(&shm, handle, file, width, height, format)
}

/// Reuse the session's SHM binding across resizes. Version 1 has no release request.
pub fn packed_buffer<D>(
    shm: &wl_shm::WlShm,
    handle: &QueueHandle<D>,
    file: &File,
    width: u32,
    height: u32,
    format: wl_shm::Format,
) -> Result<wl_buffer::WlBuffer, Box<dyn std::error::Error>>
where
    D: Dispatch<wl_shm_pool::WlShmPool, ()> + Dispatch<wl_buffer::WlBuffer, ()> + 'static,
{
    let len = image_bytes(width as i32, height as i32)?;
    let pool = stilra_wlclient::ShmPool::from_file(shm, handle, file, len as i32);

    Ok(pool.packed_buffer((width as i32, height as i32), format, ()))
}

/// A `width` x `height` buffer filled with `pixel`, with its backing file.
///
/// ```ignore
/// let format = wl_shm::Format::Xrgb8888;
/// let (buffer, _file) = harness::solid_buffer(&globals, handle, 1, 1, format, 0xff00_00ff)?;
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
    let len = image_bytes(width as i32, height as i32)?;
    let file = shm_file(len)?;
    file.write_all_at(&pixel.to_le_bytes().repeat(len / 4), 0)?;
    let buffer = file_buffer(globals, handle, &file, width, height, format)?;

    Ok((buffer, file))
}

/// SHM pools and strides must fit Wayland's signed fields.
pub fn image_bytes(width: i32, height: i32) -> io::Result<usize> {
    width
        .checked_mul(4)
        .and_then(|row| row.checked_mul(height))
        .filter(|_| width > 0 && height > 0)
        .map(|len| len as usize)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid image dimensions"))
}

/// For one-shot buffers only. No callback or sync substitutes for release.
macro_rules! destroy_released {
    ($state:ty) => {
        impl Dispatch<wl_buffer::WlBuffer, ()> for $state {
            fn event(
                _: &mut Self,
                buffer: &wl_buffer::WlBuffer,
                event: wl_buffer::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let wl_buffer::Event::Release = event {
                    buffer.destroy();
                }
            }
        }
    };
}

pub(crate) use destroy_released;

#[cfg(test)]
pub fn test_shm<D>(conn: &Connection, handle: &QueueHandle<D>) -> wl_shm::WlShm
where
    D: Dispatch<wl_shm::WlShm, ()> + 'static,
{
    struct Registry;
    wayland_client::delegate_noop!(Registry: ignore wl_registry::WlRegistry);
    let queue = conn.new_event_queue::<Registry>();
    let registry = conn.display().get_registry(&queue.handle(), ());
    registry.bind(1, 1, handle, ())
}
