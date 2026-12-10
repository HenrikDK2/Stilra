//! `stilra-fakes wl-window` against a scripted compositor that records what the client sends:
//! app id, title, the committed pixels, and that it keeps running until the window is closed.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use stilra_test::{KillOnDrop, wait_readable};
use wayland_protocols::xdg::shell::server::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};

use wayland_server::protocol::{
    wl_buffer::{self, WlBuffer},
    wl_compositor::{self, WlCompositor},
    wl_shm::{self, WlShm},
    wl_shm_pool::{self, WlShmPool},
    wl_surface::{self, WlSurface},
};

use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource,
    backend::{ClientData, ClientId, DisconnectReason},
};

struct Pool(Arc<File>);

struct Pixels {
    file: Arc<File>,
    offset: u64,
    size: (i32, i32),
}

#[derive(Default)]
struct Compositor {
    app_id: Option<String>,
    title: Option<String>,
    buffer: Option<(Arc<File>, u64, (i32, i32))>,
    committed: Option<Vec<u8>>,
    toplevel: Option<XdgToplevel>,
    surface: Option<XdgSurface>,
}

struct Nothing;

impl ClientData for Nothing {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

macro_rules! global {
    ($interface:ty) => {
        impl GlobalDispatch<$interface, ()> for Compositor {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                new: New<$interface>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                init.init(new, ());
            }
        }
    };
}

global!(WlCompositor);
global!(WlShm);
global!(XdgWmBase);

impl Dispatch<WlCompositor, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlCompositor,
        request: wl_compositor::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_compositor::Request::CreateSurface { id } = request {
            init.init(id, ());
        }
    }
}

impl Dispatch<WlSurface, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &WlSurface,
        request: wl_surface::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            wl_surface::Request::Attach {
                buffer: Some(buffer),
                ..
            } => {
                let pixels = buffer.data::<Pixels>().expect("buffer data");
                state.buffer = Some((pixels.file.clone(), pixels.offset, pixels.size));
            }
            wl_surface::Request::Commit => {
                if let Some((file, offset, (width, height))) = state.buffer.take() {
                    let mut bytes = vec![0u8; (width * height * 4) as usize];
                    file.read_exact_at(&mut bytes, offset).expect("pixels");
                    state.committed = Some(bytes);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlShm, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlShm,
        request: wl_shm::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm::Request::CreatePool { id, fd, .. } = request {
            init.init(id, Pool(Arc::new(File::from(fd))));
        }
    }
}

impl Dispatch<WlShmPool, Pool> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        pool: &WlShmPool,
        request: wl_shm_pool::Request,
        data: &Pool,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let wl_shm_pool::Request::CreateBuffer {
            id,
            offset,
            width,
            height,
            ..
        } = request
        {
            let _ = pool;
            init.init(
                id,
                Pixels {
                    file: data.0.clone(),
                    offset: offset as u64,
                    size: (width, height),
                },
            );
        }
    }
}

impl Dispatch<WlBuffer, Pixels> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: wl_buffer::Request,
        _: &Pixels,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<XdgWmBase, ()> for Compositor {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &XdgWmBase,
        request: xdg_wm_base::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_wm_base::Request::GetXdgSurface { id, .. } = request {
            init.init(id, ());
        }
    }
}

impl Dispatch<XdgSurface, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        surface: &XdgSurface,
        request: xdg_surface::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let xdg_surface::Request::GetToplevel { id } = request {
            let toplevel = init.init(id, ());
            toplevel.configure(0, 0, vec![]);
            surface.configure(1);
            state.toplevel = Some(toplevel);
            state.surface = Some(surface.clone());
        }
    }
}

impl Dispatch<XdgToplevel, ()> for Compositor {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &XdgToplevel,
        request: xdg_toplevel::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        match request {
            xdg_toplevel::Request::SetAppId { app_id } => state.app_id = Some(app_id),
            xdg_toplevel::Request::SetTitle { title } => state.title = Some(title),
            _ => {}
        }
    }
}

/// Runs the binary against a compositor that sends `close` once the first buffer is committed;
/// returns the compositor state and whether the client printed `mapped` and exited cleanly.
fn run(arguments: &[&str]) -> (Compositor, bool) {
    let runtime = std::env::temp_dir().join(format!("stilra-wl-{}", std::process::id()));
    std::fs::create_dir_all(&runtime).expect("runtime dir");
    let socket = ListeningSocket::bind_absolute(runtime.join("wayland-test")).expect("socket");
    let mut display = Display::<Compositor>::new().expect("display");
    let mut handle = display.handle();
    handle.create_global::<Compositor, WlCompositor, ()>(4, ());
    handle.create_global::<Compositor, WlShm, ()>(1, ());
    handle.create_global::<Compositor, XdgWmBase, ()>(1, ());
    let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-fakes"));
    command
        .arg("wl-window")
        .args(arguments)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("WAYLAND_DISPLAY", "wayland-test")
        .stdout(Stdio::piped());
    let mut child = KillOnDrop::spawn(&mut command).expect("spawn");
    let mut state = Compositor::default();

    wait_readable(socket.as_fd());
    let stream = socket.accept().expect("accept").expect("client");
    handle
        .insert_client(stream, Arc::new(Nothing))
        .expect("insert");

    while state.committed.is_none() {
        wait_readable(display.backend().poll_fd());
        display.dispatch_clients(&mut state).expect("dispatch");
        display.flush_clients().expect("flush");
    }

    let toplevel = state.toplevel.clone().expect("toplevel");
    let mut line = String::new();

    // `mapped` follows the client's round trip, which the server answers while it waits.
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    while line.is_empty() {
        display.dispatch_clients(&mut state).expect("dispatch");
        display.flush_clients().expect("flush");
        wait_readable(reader.get_ref().as_fd());
        reader.read_line(&mut line).expect("line");
    }

    toplevel.close();
    display.flush_clients().expect("flush");
    let status = child.wait().expect("exit");
    drop(std::fs::remove_dir_all(&runtime));

    (state, line == "mapped\n" && status.success())
}

#[test]
fn maps_a_solid_window_with_app_id_and_title() {
    let (state, mapped) = run(&[
        "journey-app",
        "--title",
        "Journey",
        "--size",
        "64x32",
        "--color",
        "336699",
    ]);

    assert!(
        mapped,
        "prints `mapped` and exits when the window is closed"
    );
    assert_eq!(state.app_id.as_deref(), Some("journey-app"));
    assert_eq!(state.title.as_deref(), Some("Journey"));
    let pixels = state.committed.expect("committed buffer");
    assert_eq!(pixels.len(), 64 * 32 * 4);
    assert!(
        pixels
            .chunks(4)
            .all(|pixel| pixel == [0x99, 0x66, 0x33, 0xff]),
        "every pixel is 0xff336699"
    );
}
