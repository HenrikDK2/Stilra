//! Shared harness for hostile-client tests: a headless compositor, a mapped window and
//! generic client state. Each submodule is one limit a client must not be able to bypass.

use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

use stilra_test::{KillOnDrop, Sandbox};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_data_device::WlDataDevice,
        wl_data_device_manager::WlDataDeviceManager, wl_data_offer::WlDataOffer,
        wl_data_source::WlDataSource, wl_registry::WlRegistry, wl_seat::WlSeat, wl_shm::WlShm,
        wl_shm_pool::WlShmPool, wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::XdgToplevel,
    xdg_wm_base::{self, XdgWmBase},
};

pub struct Compositor {
    process: KillOnDrop,
    sandbox: Sandbox,
}

impl Compositor {
    pub fn start(label: &str) -> Self {
        Self::start_with(label, &[])
    }

    pub fn start_with(label: &str, extra: &[&str]) -> Self {
        Self::launch(label, extra, None)
    }

    /// With `config` as the configuration file.
    pub fn start_config(label: &str, config: &str, extra: &[&str]) -> Self {
        Self::launch(label, extra, Some(config))
    }

    fn launch(label: &str, extra: &[&str], config: Option<&str>) -> Self {
        let sandbox = Sandbox::new(label);
        let mut command = Command::new(env!("CARGO_BIN_EXE_wm"));
        sandbox.apply_xdg(&mut command);

        if let Some(config) = config {
            let path = sandbox.join("wm.conf");
            std::fs::write(&path, config).unwrap();
            command.arg("--config").arg(path);
        }

        command
            .args([
                "--backend",
                "headless",
                "--socket",
                "wm-test",
                "--size",
                "320x240",
            ])
            .args(extra)
            .env("WM_TEST_COMPANIONS", "off")
            .env("WM_TEST_ANIMATIONS", "off")
            .env("WM_TEST_IDLE", "off")
            .env("WM_PORTAL", "")
            .env("VK_LOADER_DRIVERS_SELECT", "lvp_icd*")
            .env("VK_LOADER_LAYERS_DISABLE", "*")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DEBUG");
        let (process, line) = KillOnDrop::spawn_ready(&mut command).unwrap();
        assert_eq!(line, "wm-test");
        Self { process, sandbox }
    }

    pub fn connect(&self) -> Connection {
        let stream = UnixStream::connect(self.sandbox.join("runtime/wm-test")).unwrap();
        Connection::from_socket(stream).unwrap()
    }

    pub fn assert_alive(&mut self) {
        let status = self.process.try_wait().unwrap();
        assert!(status.is_none(), "compositor exited: {status:?}");
    }
}

pub fn flush(connection: &Connection) {
    loop {
        match connection.flush() {
            Ok(()) => return,
            Err(wayland_client::backend::WaylandError::Io(error))
                if error.kind() == std::io::ErrorKind::WouldBlock =>
            {
                std::thread::sleep(Duration::from_millis(2))
            }
            Err(error) => panic!("{error}"),
        }
    }
}

#[derive(Default)]
pub struct St {
    configured: Option<u32>,
    offers: usize,
    selections: usize,
    closed: bool,
}

impl Dispatch<WlRegistry, GlobalListContents> for St {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<XdgWmBase, ()> for St {
    fn event(
        _: &mut Self,
        base: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}
impl Dispatch<XdgSurface, ()> for St {
    fn event(
        state: &mut Self,
        _: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            state.configured = Some(serial);
        }
    }
}
impl Dispatch<WlDataOffer, ()> for St {
    fn event(
        state: &mut Self,
        _: &WlDataOffer,
        _: wayland_client::protocol::wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.offers += 1;
    }
}
impl Dispatch<WlDataDevice, ()> for St {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wayland_client::protocol::wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_data_device::Event::Selection { .. } = event {
            state.selections += 1;
        }
    }
    wayland_client::event_created_child!(St, WlDataDevice, [
        0 => (WlDataOffer, ()),
    ]);
}
impl Dispatch<XdgToplevel, ()> for St {
    fn event(
        state: &mut Self,
        _: &XdgToplevel,
        event: wayland_protocols::xdg::shell::client::xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wayland_protocols::xdg::shell::client::xdg_toplevel::Event::Close = event {
            state.closed = true;
        }
    }
}
delegate_noop!(St: ignore WlSeat);
delegate_noop!(St: ignore WlSurface);
delegate_noop!(St: ignore wayland_client::protocol::wl_callback::WlCallback);
delegate_noop!(St: ignore WlBuffer);
delegate_noop!(St: ignore WlShm);
delegate_noop!(St: ignore WlDataSource);
delegate_noop!(St: WlCompositor);
delegate_noop!(St: WlShmPool);
delegate_noop!(St: WlSubcompositor);
delegate_noop!(St: WlSubsurface);
delegate_noop!(St: WlDataDeviceManager);

pub struct Win {
    pub surface: WlSurface,
    _xdg: XdgSurface,
    pub top: XdgToplevel,
}

pub fn buffer(globals: &GlobalList, queue: &QueueHandle<St>, width: i32, height: i32) -> WlBuffer {
    let shm: WlShm = globals.bind(queue, 1..=1, ()).unwrap();
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len((width * height * 4) as u64).unwrap();
    let pool = shm.create_pool(file.as_fd(), width * height * 4, queue, ());
    pool.create_buffer(
        0,
        width,
        height,
        width * 4,
        wayland_client::protocol::wl_shm::Format::Xrgb8888,
        queue,
        (),
    )
}

pub fn map(globals: &GlobalList, queue: &mut EventQueue<St>, state: &mut St) -> Win {
    let handle = queue.handle();
    let comp: WlCompositor = globals.bind(&handle, 1..=4, ()).unwrap();
    let base: XdgWmBase = globals.bind(&handle, 1..=1, ()).unwrap();
    let surface = comp.create_surface(&handle, ());
    let xdg = base.get_xdg_surface(&surface, &handle, ());
    let top = xdg.get_toplevel(&handle, ());
    surface.commit();
    state.configured = None;
    while state.configured.is_none() {
        queue.blocking_dispatch(state).unwrap();
    }
    xdg.ack_configure(state.configured.unwrap());
    let content = buffer(globals, &handle, 64, 64);
    surface.attach(Some(&content), 0, 0);
    surface.damage_buffer(0, 0, 64, 64);
    surface.commit();
    queue.roundtrip(state).unwrap();
    Win {
        surface,
        _xdg: xdg,
        top,
    }
}

mod foreign;
mod limits;
mod mime;
mod shm;
mod subsurface;
mod title;
