//! A toplevel that answers resizes like a real terminal, for the resize flows.
//!
//! `resize <color> lazy|step` maps an XRGB toplevel filled with `color` and app
//! id `resize`, sized by its first configure (80x60 for 0x0). Later configures:
//!
//! - `lazy` acks at once but defers the new buffer until the next key press,
//!   printing `deferred <w>x<h>`.
//! - `step` commits at once, rounded down to 16 px cells within its 40x30 min
//!   and 200x150 max size, like a terminal with size increments.
//!
//! Every buffer commit prints `committed <w>x<h>`; keyboard focus prints `entered`.
use super::*;
use std::os::unix::fs::FileExt;

const STRIDE: i32 = 320 * 4;
const MIN: (i32, i32) = (40, 30);
const MAX: (i32, i32) = (200, 150);

struct Window {
    surface: wl_surface::WlSurface,
    pool: wl_shm_pool::WlShmPool,
    buffers: Vec<wl_buffer::WlBuffer>,
    lazy: bool,
    mapped: bool,
    deferred: bool,
    configured: (i32, i32),
}

impl Window {
    /// The buffer size this client picks for the last configured size.
    fn size(&self) -> (i32, i32) {
        let (width, height) = self.configured;

        if width == 0 || height == 0 {
            return (80, 60);
        }

        if self.lazy {
            return (width.min(320), height.min(240));
        }

        let width = (width - width % 16).clamp(MIN.0, MAX.0);
        let height = (height - height % 16).clamp(MIN.1, MAX.1);

        (width, height)
    }

    fn commit(&mut self, handle: &QueueHandle<Self>) {
        let (width, height) = self.size();
        let format = wl_shm::Format::Xrgb8888;
        let buffer = self
            .pool
            .create_buffer(0, width, height, STRIDE, format, handle, ());

        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.commit();

        // Released buffers are not reused; the flow client lives briefly.
        self.buffers.push(buffer);
        self.mapped = true;
        self.deferred = false;
        eprintln!("committed {width}x{height}");
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let color: u8 = std::env::args().nth(2).ok_or("missing color")?.parse()?;

    let lazy = match std::env::args().nth(3).as_deref() {
        Some("lazy") => true,
        Some("step") => false,
        _ => return Err("expected lazy or step".into()),
    };

    let (_, globals, mut queue) = harness::connect::<Window>()?;
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(q, 1..=1, ())?;
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=1, ())?;
    seat.get_keyboard(q, ());

    let bytes = (STRIDE * 240) as usize;
    let file = harness::shm_file(bytes)?;
    file.write_all_at(&vec![color; bytes], 0)?;
    let pool = shm.create_pool(file.as_fd(), bytes as i32, q, ());

    let surface = compositor.create_surface(q, ());
    let xdg = base.get_xdg_surface(&surface, q, ());
    let toplevel = xdg.get_toplevel(q, ());
    toplevel.set_app_id("resize".into());

    if !lazy {
        toplevel.set_min_size(MIN.0, MIN.1);
        toplevel.set_max_size(MAX.0, MAX.1);
    }

    surface.commit();

    let mut window = Window {
        surface,
        pool,
        buffers: Vec::new(),
        lazy,
        mapped: false,
        deferred: false,
        configured: (0, 0),
    };

    loop {
        queue.blocking_dispatch(&mut window)?;
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Window {
    fn event(
        window: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event {
            window.configured = (width, height);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Window {
    fn event(
        window: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let xdg_surface::Event::Configure { serial } = event else {
            return;
        };

        xdg.ack_configure(serial);

        if window.lazy && window.mapped {
            let (width, height) = window.size();
            window.deferred = true;
            eprintln!("deferred {width}x{height}");
        } else {
            window.commit(handle);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Window {
    fn event(
        window: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { .. } => eprintln!("entered"),
            wl_keyboard::Event::Key {
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if window.deferred => window.commit(handle),
            _ => {}
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Window {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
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

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Window {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Window: ignore wl_compositor::WlCompositor);
delegate_noop!(Window: ignore wl_shm::WlShm);
delegate_noop!(Window: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Window: ignore wl_buffer::WlBuffer);
delegate_noop!(Window: ignore wl_surface::WlSurface);
delegate_noop!(Window: ignore wl_seat::WlSeat);
