//! A toplevel that answers resizes like a real terminal, for the resize flows.
//!
//! `resize <color> lazy|step|late` maps an XRGB toplevel filled with `color` and app
//! id `resize`, sized by its first configure (80x64 for 0x0). Later configures:
//!
//! - `lazy` acks at once but defers the new buffer until the next key press,
//!   printing `deferred <w>x<h>`.
//! - `step` commits at once, rounded down to 16 px cells within its 40x30 min
//!   and 200x150 max size, like a terminal with size increments.
//! - `late` never acks them: it answers each with a buffer 16 px narrower than
//!   its last one, like a busy terminal still drawing at its old size.
//!
//! Every configure prints `configure <w>x<h>`, every buffer commit
//! `committed <w>x<h>`; keyboard focus prints `entered`.
use super::*;
use std::os::unix::fs::FileExt;
use stilra_wlclient::{ignore_registry, noop_core, xdg_ping};

const STRIDE: i32 = 320 * 4;
const MIN: (i32, i32) = (40, 30);
const MAX: (i32, i32) = (200, 150);

/// How the window answers configures after it maps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Lazy,
    Step,
    Late,
}

struct Window {
    surface: wl_surface::WlSurface,
    pool: wl_shm_pool::WlShmPool,
    mode: Mode,
    mapped: bool,
    deferred: bool,
    configured: (i32, i32),
    /// Size of the last committed buffer.
    last: (i32, i32),
}

impl Window {
    /// The buffer size this client picks for the last configured size.
    fn size(&self) -> (i32, i32) {
        let (width, height) = self.configured;

        if self.mode == Mode::Late && self.mapped {
            return ((self.last.0 - 16).max(1), self.last.1);
        }

        if width <= 0 || height <= 0 {
            return (80, 64);
        }

        if self.mode != Mode::Step {
            return (width.min(320), height.min(240));
        }

        let width = (width - width % 16).clamp(MIN.0, MAX.0);
        let height = (height - height % 16).clamp(MIN.1, MAX.1);

        (width, height)
    }

    fn commit(&mut self, handle: &QueueHandle<Self>, connection: &Connection) {
        let (width, height) = self.size();
        let format = wl_shm::Format::Xrgb8888;
        let buffer = self
            .pool
            .create_buffer(0, width, height, STRIDE, format, handle, ());

        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.commit();

        self.last = (width, height);
        self.mapped = true;
        self.deferred = false;

        // A sync reply confirms the compositor consumed this specific commit.
        connection.display().sync(handle, (width, height));
    }
}

/// Lets the small `float`, `fullscreen-float` and `title` windows of the main flow
/// client follow their configured size within their 40x30 to 120x90 limits, like
/// real apps; fullscreen ignores the limits.
pub(super) struct Follow {
    pub(super) pool: wl_shm_pool::WlShmPool,
    pub(super) format: wl_shm::Format,
    pub(super) size: (i32, i32),
    /// A configure picked a new size; the next draw commits it.
    pub(super) resized: bool,
}

impl Follow {
    /// A new buffer when the configure changes the size this window draws.
    pub(super) fn configure(
        &mut self,
        (width, height): (i32, i32),
        fullscreen: bool,
        handle: &QueueHandle<Client>,
    ) -> Option<wl_buffer::WlBuffer> {
        // 0x0 asks for the preferred size.
        let size = if width <= 0 || height <= 0 {
            (80, 60)
        } else if fullscreen {
            (width.min(320), height.min(240))
        } else {
            (width.clamp(40, 120), height.clamp(30, 90))
        };

        if size == self.size {
            return None;
        }

        self.size = size;
        self.resized = true;

        Some(
            self.pool
                .create_buffer(0, size.0, size.1, STRIDE, self.format, handle, ()),
        )
    }
}

impl Client {
    /// Draw the next frames at the configured size when this window follows it.
    pub(super) fn follow_configure(
        &mut self,
        size: (i32, i32),
        fullscreen: bool,
        handle: &QueueHandle<Self>,
    ) {
        if let Some(follow) = &mut self.follow
            && let Some(buffer) = follow.configure(size, fullscreen, handle)
        {
            // Unsubmitted or already released buffers have no future release event.
            let previous = std::mem::replace(&mut self.buffer, buffer);
            if !self.busy.contains(&previous) {
                previous.destroy();
            }
        }
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let color: u8 = std::env::args().nth(2).ok_or("missing color")?.parse()?;

    let mode = match std::env::args().nth(3).as_deref() {
        Some("lazy") => Mode::Lazy,
        Some("step") => Mode::Step,
        Some("late") => Mode::Late,
        _ => return Err("expected lazy, step or late".into()),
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

    if mode == Mode::Step {
        toplevel.set_min_size(MIN.0, MIN.1);
        toplevel.set_max_size(MAX.0, MAX.1);
    }

    surface.commit();

    let mut window = Window {
        surface,
        pool,
        mode,
        mapped: false,
        deferred: false,
        configured: (0, 0),
        last: (0, 0),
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
            eprintln!("configure {width}x{height}");
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Window {
    fn event(
        window: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        connection: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let xdg_surface::Event::Configure { serial } = event else {
            return;
        };

        if window.mode == Mode::Late && window.mapped {
            window.commit(handle, connection);
            return;
        }

        xdg.ack_configure(serial);

        if window.mode == Mode::Lazy && window.mapped {
            let (width, height) = window.size();
            window.deferred = true;
            eprintln!("deferred {width}x{height}");
        } else {
            window.commit(handle, connection);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Window {
    fn event(
        window: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        connection: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { .. } => eprintln!("entered"),
            wl_keyboard::Event::Key {
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if window.deferred => window.commit(handle, connection),
            _ => {}
        }
    }
}

xdg_ping!(Window);

ignore_registry!(Window);

noop_core!(
    Window: wl_compositor::WlCompositor, wl_shm::WlShm, wl_shm_pool::WlShmPool,
    wl_surface::WlSurface, wl_seat::WlSeat
);

harness::destroy_released!(Window);

impl Dispatch<wl_callback::WlCallback, (i32, i32)> for Window {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        &(width, height): &(i32, i32),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            eprintln!("committed {width}x{height}");
        }
    }
}

#[test]
fn delayed_release_retires_only_the_corresponding_resize_buffer() {
    use wayland_client::Proxy;
    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue::<Window>();
    let handle = &queue.handle();
    let shm = harness::test_shm(&conn, handle);

    let buffer = |width| {
        let file = harness::shm_file(16).unwrap();
        let format = wl_shm::Format::Xrgb8888;
        harness::packed_buffer(&shm, handle, &file, width, 1, format).unwrap()
    };
    let mut window = Window {
        surface: wl_surface::WlSurface::inert(conn.backend().downgrade()),
        pool: wl_shm_pool::WlShmPool::inert(conn.backend().downgrade()),
        mode: Mode::Step,
        mapped: true,
        deferred: false,
        configured: (0, 0),
        last: (4, 1),
    };

    let first = buffer(3);
    let next = buffer(4);
    let callback = wl_callback::WlCallback::inert(conn.backend().downgrade());
    let done = wl_callback::Event::Done { callback_data: 1 };
    Window::event(&mut window, &callback, done, &(3, 1), &conn, handle);
    assert!(first.is_alive() && next.is_alive());
    Window::event(
        &mut window,
        &first,
        wl_buffer::Event::Release,
        &(),
        &conn,
        handle,
    );
    assert!(!first.is_alive());
    assert!(next.is_alive());
}

#[cfg(test)]
mod follow;
