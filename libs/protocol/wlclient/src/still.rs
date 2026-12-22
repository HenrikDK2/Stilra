//! Single-frame XRGB stills through ext-image-copy-capture.

use std::{error::Error, fs::File, os::fd::AsFd, os::unix::fs::FileExt};

use stilra_sys::memory::{OutputMemory, pixel_bytes_mut};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop, event_created_child,
    globals::registry_queue_init, protocol::wl_shm,
};

use wayland_protocols::ext::{
    foreign_toplevel_list::v1::client::{
        ext_foreign_toplevel_handle_v1 as window, ext_foreign_toplevel_list_v1 as windows,
    },
    image_capture_source::v1::client::{
        ext_foreign_toplevel_image_capture_source_manager_v1 as window_source,
        ext_image_capture_source_v1::ExtImageCaptureSourceV1,
        ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1,
    },
    image_copy_capture::v1::client::{
        ext_image_copy_capture_frame_v1 as frame, ext_image_copy_capture_manager_v1 as manager,
        ext_image_copy_capture_session_v1 as session,
    },
};

use crate::{Globals, OutputHandler, OutputId, Outputs, Size};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Pixels per read: small enough that the opaque pass finds them in the cache.
const CHUNK: usize = 32 * 1024;

/// Reads `count` XRGB pixels straight into place and makes them opaque.
fn read_opaque(file: &File, count: usize) -> std::io::Result<Vec<u32>> {
    let mut pixels = vec![0; count];

    for (index, chunk) in pixels.chunks_mut(CHUNK).enumerate() {
        let offset = (index * CHUNK * size_of::<u32>()) as u64;
        file.read_exact_at(pixel_bytes_mut(chunk), offset)?;

        for pixel in chunk {
            *pixel |= 0xff00_0000;
        }
    }

    Ok(pixels)
}

/// One tightly packed screenshot in 0xFFRRGGBB.
pub struct Still {
    pub size: Size,
    pub pixels: Vec<u32>,
}

/// Capture output or toplevel stills, with optional pointer compositing.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let connection = stilra_wlclient::wayland_client::Connection::connect_to_env()?;
/// let mut capture = stilra_wlclient::still::Capture::new(&connection)?;
/// let name = capture.outputs().next().unwrap().to_owned();
/// let still = capture.output(&name)?;
/// println!("{:?}", still.size);
/// # Ok(())
/// # }
/// ```
pub struct Capture {
    queue: EventQueue<Events>,
    globals: Globals,
    manager: manager::ExtImageCopyCaptureManagerV1,
    shm: wl_shm::WlShm,
    events: Events,
    cursor: bool,
}

impl Capture {
    pub fn new(connection: &Connection) -> Result<Self> {
        let (list, mut queue) = registry_queue_init::<Events>(connection)?;
        let globals = Globals::new(list);
        let handle = queue.handle();
        let manager = globals.bind(&handle, 1)?;
        let shm = globals.bind(&handle, 1)?;
        let mut events = Events {
            outputs: Outputs::new(&globals, &handle),
            ..Events::default()
        };

        queue.roundtrip(&mut events)?;

        Ok(Self {
            queue,
            globals,
            manager,
            shm,
            events,
            cursor: false,
        })
    }

    pub fn outputs(&self) -> impl Iterator<Item = &str> {
        self.events.outputs.iter().map(crate::Output::name)
    }

    /// Include the pointer in subsequent captures when it intersects the source.
    pub fn include_pointer(&mut self, include: bool) {
        self.cursor = include;
    }

    pub fn output(&mut self, connector: &str) -> Result<Still> {
        let output = self
            .events
            .outputs
            .iter()
            .find(|output| output.name() == connector)
            .ok_or("capture output disappeared")?;
        let handle = self.queue.handle();
        let sources: ExtOutputImageCaptureSourceManagerV1 = self.globals.bind(&handle, 1)?;
        let source = sources.create_source(output.wl_output(), &handle, ());
        sources.destroy();

        self.capture(source)
    }

    pub fn window(&mut self, identifier: &str) -> Result<Still> {
        let handle = self.queue.handle();
        let list: windows::ExtForeignToplevelListV1 = self.globals.bind(&handle, 1)?;
        self.queue.roundtrip(&mut self.events)?;
        list.stop();
        self.queue.roundtrip(&mut self.events)?;
        list.destroy();
        let sources: window_source::ExtForeignToplevelImageCaptureSourceManagerV1 =
            self.globals.bind(&handle, 1)?;
        let windows = std::mem::take(&mut self.events.windows);
        let source = windows
            .iter()
            .find(|(_, id)| id == identifier)
            .map(|(window, _)| sources.create_source(window, &handle, ()));

        for (window, _) in windows {
            window.destroy();
        }

        sources.destroy();

        self.capture(source.ok_or("capture window disappeared")?)
    }

    fn capture(&mut self, source: ExtImageCaptureSourceV1) -> Result<Still> {
        self.queue.roundtrip(&mut self.events)?;
        self.events.constraints = Constraints::default();
        let handle = self.queue.handle();
        let mut options = manager::Options::empty();
        options.set(manager::Options::PaintCursors, self.cursor);
        let session = self.manager.create_session(&source, options, &handle, ());
        source.destroy();
        let result = self.read_frame(&session);
        session.destroy();

        result
    }

    fn read_frame(&mut self, session: &session::ExtImageCopyCaptureSessionV1) -> Result<Still> {
        let handle = self.queue.handle();

        while !self.events.constraints.done {
            self.queue.blocking_dispatch(&mut self.events)?;
        }

        let constraints = &self.events.constraints;
        let size = constraints
            .size
            .filter(|_| constraints.xrgb && !constraints.stopped)
            .ok_or("capture has no XRGB buffer")?;
        let count = size.area();
        let length = count
            .checked_mul(4)
            .filter(|length| *length <= i32::MAX as usize)
            .ok_or("capture buffer is too large")?;
        let (_, file) = OutputMemory::wayland_pool(length)?;
        let pool = self
            .shm
            .create_pool(file.as_fd(), length as i32, &handle, ());
        let buffer = pool.create_buffer(
            0,
            size.width as i32,
            size.height as i32,
            size.width as i32 * 4,
            wl_shm::Format::Xrgb8888,
            &handle,
            (),
        );
        pool.destroy();
        self.events.ready = None;
        let frame = session.create_frame(&handle, ());
        frame.attach_buffer(&buffer);
        frame.damage_buffer(0, 0, size.width as i32, size.height as i32);
        frame.capture();
        let result = self.wait_frame();
        frame.destroy();
        buffer.destroy();
        result?;

        Ok(Still {
            size,
            pixels: read_opaque(&file, count)?,
        })
    }

    fn wait_frame(&mut self) -> Result<()> {
        while self.events.ready.is_none() && !self.events.constraints.stopped {
            self.queue.blocking_dispatch(&mut self.events)?;
        }

        self.events
            .ready
            .filter(|ready| *ready)
            .map(|_| ())
            .ok_or("capture failed".into())
    }
}

#[derive(Default)]
struct Constraints {
    size: Option<Size>,
    xrgb: bool,
    done: bool,
    stopped: bool,
}

#[derive(Default)]
struct Events {
    outputs: Outputs,
    windows: Vec<(window::ExtForeignToplevelHandleV1, String)>,
    constraints: Constraints,
    ready: Option<bool>,
}

crate::delegate_core!(Events);
crate::delegate_outputs!(Events);
delegate_noop!(Events: ignore manager::ExtImageCopyCaptureManagerV1);
delegate_noop!(Events: ignore ExtOutputImageCaptureSourceManagerV1);
delegate_noop!(Events: ignore window_source::ExtForeignToplevelImageCaptureSourceManagerV1);
delegate_noop!(Events: ignore ExtImageCaptureSourceV1);
delegate_noop!(Events: ignore wayland_client::protocol::wl_buffer::WlBuffer);

impl OutputHandler for Events {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, _: OutputId) {}
    fn output_removed(&mut self, _: OutputId) {}
}

mod events;

#[test]
fn a_capture_is_read_in_order_and_made_opaque_across_chunks() {
    // One pixel past two chunks, with every byte lane and an unset alpha.
    let count = 2 * CHUNK + 1;
    let source: Vec<u32> = (0..count as u32)
        .map(|index| index.wrapping_mul(2_654_435_761))
        .collect();
    let (_, file) = OutputMemory::wayland_pool(count * 4).unwrap();
    file.write_all_at(stilra_sys::memory::pixel_bytes(&source), 0)
        .unwrap();

    let pixels = read_opaque(&file, count).unwrap();
    assert_eq!(pixels.capacity(), count);
    assert!(
        pixels
            .iter()
            .zip(&source)
            .all(|(read, source)| *read == source | 0xff00_0000)
    );
    assert!(read_opaque(&file, count + CHUNK).is_err(), "a short file");
}
