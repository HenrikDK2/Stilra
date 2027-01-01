//! A Wayland client living in the test process, on one end of a socket pair.
//!
//! It never blocks: [`Client::dispatch`] reads what the compositor already sent and
//! runs the handlers. Windows are xdg toplevels painted with one opaque shm colour;
//! each configure is acked and answered with a buffer of the configured size.

#[cfg(feature = "unit-tests")]
mod globals;
mod seat;

use std::{
    io::{self, Write},
    os::{fd::AsFd, unix::net::UnixStream},
};
use stilra_wlclient::{noop_core, xdg_ping};

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    backend::WaylandError,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_compositor::WlCompositor, wl_shm,
        wl_shm_pool::WlShmPool, wl_surface::WlSurface,
    },
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

/// Size of a window the compositor leaves to the client (configure 0x0).
const DEFAULT_SIZE: (i32, i32) = (400, 300);

pub struct Client {
    pub connection: Connection,
    pub queue: EventQueue<Handlers>,
    pub handlers: Handlers,
    syncs: u32,
}

/// Index of a window in its client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowId(pub usize);

#[derive(Default)]
pub struct Handlers {
    input: Vec<(u32, bool)>,
    #[cfg(feature = "unit-tests")]
    pub axes: Vec<wayland_client::protocol::wl_pointer::Event>,
    pub compositor: Option<WlCompositor>,
    pub shm: Option<wl_shm::WlShm>,
    #[cfg(feature = "unit-tests")]
    pub icons: Option<globals::IconManager>,
    #[cfg(feature = "unit-tests")]
    pub viewporter: Option<globals::Viewporter>,
    #[cfg(feature = "unit-tests")]
    pub layer_shell: Option<globals::Shell>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    synced: u32,
    pub windows: Vec<Window>,
    pub clipboard: crate::clipboard::Clipboard,
}

pub struct Window {
    pub surface: WlSurface,
    pub xdg: xdg_surface::XdgSurface,
    pub toplevel: xdg_toplevel::XdgToplevel,
    color: u32,
    /// The attached shm buffer. Destroyed once replaced or with the window: a live buffer
    /// holds its pool, and the compositor caps the pools a client may hold.
    buffer: Option<WlBuffer>,
    /// Size from the latest toplevel configure; 0 leaves it to the client.
    pending: (i32, i32),
    /// Buffer pixels per logical pixel, as a client drawing for a high-density output.
    #[cfg(feature = "unit-tests")]
    pub buffer_scale: i32,
    /// Logical size of the attached buffer; `None` until the first configure is answered.
    pub size: Option<(i32, i32)>,
    pub configures: u32,
    pub maximized: bool,
    /// The compositor asked it to close and the client destroyed it.
    pub closed: bool,
}

impl Client {
    /// Connects on `stream` and binds the globals windows need.
    pub fn connect(stream: UnixStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let connection = Connection::from_socket(stream).map_err(io::Error::other)?;
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());

        Ok(Self {
            connection,
            queue,
            handlers: Handlers::default(),
            syncs: 0,
        })
    }

    /// Sends `wl_display.sync`; [`Client::synced`] reports when its reply arrived.
    pub fn sync(&mut self) -> u32 {
        self.syncs += 1;
        self.connection
            .display()
            .sync(&self.queue.handle(), self.syncs);

        self.syncs
    }

    pub fn synced(&self, sync: u32) -> bool {
        self.handlers.synced >= sync
    }

    /// Flushes requests, reads available events and runs their handlers.
    pub fn dispatch(&mut self) -> io::Result<()> {
        self.flush()?;

        crate::wayland::dispatch_available(&mut self.queue, &mut self.handlers)
            .map_err(io::Error::other)?;

        self.flush()
    }

    pub fn flush(&self) -> io::Result<()> {
        match self.connection.flush() {
            Ok(()) => Ok(()),
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(io::Error::other(error)),
        }
    }

    /// Creates a toplevel painted `color` (0xRRGGBB); it maps once the compositor
    /// configured it and a step delivered the answer.
    pub fn create_window(&mut self, app_id: &str, color: u32) -> WindowId {
        let qh = self.queue.handle();
        let handlers = &mut self.handlers;
        let index = handlers.windows.len();
        let compositor = handlers.compositor.as_ref().expect("wl_compositor bound");
        let wm_base = handlers.wm_base.as_ref().expect("xdg_wm_base bound");
        let surface = compositor.create_surface(&qh, ());
        let xdg = wm_base.get_xdg_surface(&surface, &qh, index);
        let toplevel = xdg.get_toplevel(&qh, index);
        toplevel.set_app_id(app_id.to_owned());
        toplevel.set_title(app_id.to_owned());
        surface.commit();
        handlers.windows.push(Window {
            surface,
            xdg,
            toplevel,
            color: color | 0xff00_0000,
            buffer: None,
            pending: (0, 0),
            #[cfg(feature = "unit-tests")]
            buffer_scale: 1,
            size: None,
            configures: 0,
            maximized: false,
            closed: false,
        });

        WindowId(index)
    }

    /// Destroys the toplevel with its xdg surface and surface, as a client closing a window.
    pub fn destroy_window(&mut self, id: WindowId) {
        let window = &mut self.handlers.windows[id.0];
        window.toplevel.destroy();
        window.xdg.destroy();
        window.surface.destroy();

        if let Some(buffer) = window.buffer.take() {
            buffer.destroy();
        }

        window.closed = true;
    }

    pub fn window(&self, id: WindowId) -> &Window {
        &self.handlers.windows[id.0]
    }
}

impl Handlers {
    fn answer(&mut self, index: usize, qh: &QueueHandle<Self>) -> io::Result<()> {
        let shm = self.shm.as_ref().expect("wl_shm bound");
        let window = &mut self.windows[index];

        let (w, h) = match window.pending {
            (0, _) | (_, 0) => DEFAULT_SIZE,
            size => size,
        };

        let mut replaced = None;

        if window.size != Some((w, h)) {
            #[cfg(feature = "unit-tests")]
            let scale = window.buffer_scale;
            #[cfg(not(feature = "unit-tests"))]
            let scale = 1;
            let (buffer_w, buffer_h) = (w * scale, h * scale);
            let buffer = solid_buffer(shm, qh, (buffer_w, buffer_h), window.color)?;
            window.surface.set_buffer_scale(scale);
            window.surface.attach(Some(&buffer), 0, 0);
            window.surface.damage_buffer(0, 0, buffer_w, buffer_h);
            window.size = Some((w, h));
            replaced = window.buffer.replace(buffer);
        }

        window.surface.commit();

        if let Some(buffer) = replaced {
            buffer.destroy();
        }

        Ok(())
    }
}

/// A `w`x`h` XRGB8888 shm buffer filled with `color`.
pub fn solid_buffer(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<Handlers>,
    (w, h): (i32, i32),
    color: u32,
) -> io::Result<WlBuffer> {
    let path = std::env::temp_dir().join(format!(
        "wm-fixture-shm-{}-{:?}-{w}x{h}-{color:08x}",
        std::process::id(),
        std::thread::current().id()
    ));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    // Repeating by doubling copies; a flattened byte iterator dominated window benches.
    let pixels = color.to_le_bytes().repeat((w * h) as usize);
    file.write_all(&pixels)?;
    let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
    let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, qh, ());
    pool.destroy();

    Ok(buffer)
}

stilra_wlclient::on_global!(Handlers: |state, registry, name, interface, version, qh| {
        match interface.as_str() {
            "wl_compositor" => {
                state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
            }
            "wl_shm" => state.shm = Some(registry.bind(name, 1, qh, ())),
            "xdg_wm_base" => state.wm_base = Some(registry.bind(name, version.min(6), qh, ())),
            #[cfg(feature = "unit-tests")]
            "xdg_toplevel_icon_manager_v1" => state.icons = Some(registry.bind(name, 1, qh, ())),
            #[cfg(feature = "unit-tests")]
            "wp_viewporter" => state.viewporter = Some(registry.bind(name, 1, qh, ())),
            #[cfg(feature = "unit-tests")]
            "zwlr_layer_shell_v1" => state.layer_shell = Some(registry.bind(name, 1, qh, ())),
            "wl_seat" => {
                state.clipboard.seat = Some(registry.bind(name, version.min(5), qh, ()));
                state.clipboard.bound(qh);
            }
            "wl_data_device_manager" => {
                state.clipboard.manager = Some(registry.bind(name, version.min(3), qh, ()));
                state.clipboard.bound(qh);
            }
            _ => {}
        }
});

impl Dispatch<WlCallback, u32> for Handlers {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        sync: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.synced = state.synced.max(*sync);
    }
}

xdg_ping!(Handlers);

impl Dispatch<xdg_surface::XdgSurface, usize> for Handlers {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        index: &usize,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            state.windows[*index].configures += 1;
            state.answer(*index, qh).expect("answer configure");
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, usize> for Handlers {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let window = &mut state.windows[*index];

        match event {
            _ if window.closed => {}
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                let maximized = (xdg_toplevel::State::Maximized as u32).to_ne_bytes();
                window.maximized = states.as_chunks::<4>().0.contains(&maximized);
                window.pending = (width, height);
            }
            // Like an app without unsaved work: destroy the window at once.
            xdg_toplevel::Event::Close => {
                window.toplevel.destroy();
                window.xdg.destroy();
                window.surface.destroy();
                window.closed = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_shm::WlShm, ()> for Handlers {
    fn event(
        _: &mut Self,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

noop_core!(Handlers: WlCompositor, WlSurface, WlShmPool, WlBuffer);
