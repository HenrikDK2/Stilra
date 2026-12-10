//! Compositor-case helpers: a test client whose window holds a patterned image.
//!
//! The fixture's own test clients paint one flat colour, which the compositor keeps
//! as a solid pixel and never as a texture alone. Cases about textured-only surfaces
//! (hidden commits, device loss) need real image content, like the Python suite's
//! `wm-bench surface step`: [`Painter`] commits a pattern per [`Painter::paint`] and
//! otherwise answers a configure of unchanged size without drawing.
//!
//! The painter lives in the test process on a [`connect_external`] socket pair; it
//! never blocks. [`Painter::settle`] serves the compositor and the painter until a
//! `wl_display.sync` round trip completes. Large commits to a textured window are
//! copied on a compositor worker thread, off the frozen clock: [`Painter::until`]
//! waits for them the way `Journey::until` waits for child apps, so a commit applies
//! at the virtual time it was sent.
//!
//! [`connect_external`]: wm::testing::Fixture::connect_external

use crate::Journey;
use std::{
    io::{self, Write},
    os::fd::AsFd,
    time::Duration,
};
use stilra_sys::event::wait_readable;
use wm::testing::Control;

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::{
        wl_buffer::WlBuffer, wl_callback::WlCallback, wl_compositor::WlCompositor, wl_registry,
        wl_shm, wl_shm_pool::WlShmPool, wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

/// Round trips one settle may take before the painter calls the compositor stuck.
const SETTLE_LIMIT: usize = 1_000;
/// One frame at the harness's default 120 Hz: the clock step of an idle wait.
const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 120);
/// Virtual time one wait may advance before the case fails (as `Journey::until`).
const WAIT_LIMIT: Duration = Duration::from_secs(4);

/// One xdg toplevel painted with [`pattern`] pixels.
pub struct Painter {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    syncs: u32,
}

#[derive(Default)]
struct State {
    compositor: Option<WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    surface: Option<WlSurface>,
    synced: u32,
    /// Size from the latest toplevel configure.
    pending: (i32, i32),
    /// Size of the attached buffer.
    size: Option<(i32, i32)>,
    seed: u8,
    /// Buffers committed so far (the window's frames).
    commits: u32,
    /// Buffers the compositor released: their commit applied.
    released: u32,
}

impl Painter {
    /// Connects, creates a toplevel `app_id` painted with `seed`, and waits for it
    /// to map.
    pub fn open(journey: &mut Journey, app_id: &str, seed: u8) -> Self {
        let stream = journey.connect_external();
        stream.set_nonblocking(true).expect("nonblocking painter");
        let connection = Connection::from_socket(stream).expect("painter connection");
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut painter = Self {
            connection,
            queue,
            state: State {
                seed,
                ..State::default()
            },
            syncs: 0,
        };
        painter.settle(journey);

        let qh = painter.queue.handle();
        let state = &mut painter.state;
        let surface = state
            .compositor
            .as_ref()
            .expect("wl_compositor")
            .create_surface(&qh, ());
        let wm_base = state.wm_base.as_ref().expect("xdg_wm_base");
        let toplevel = wm_base
            .get_xdg_surface(&surface, &qh, ())
            .get_toplevel(&qh, ());
        toplevel.set_app_id(app_id.to_owned());
        toplevel.set_title(app_id.to_owned());
        surface.commit();
        state.surface = Some(surface);
        painter.settle(journey);
        journey.until("the painted window to map", |journey| {
            journey
                .windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some(app_id))
        });

        painter
    }

    /// Commits one new frame painted with `seed` at the current size, then settles.
    pub fn paint(&mut self, journey: &mut Journey, seed: u8) {
        let qh = self.queue.handle();
        self.state.seed = seed;
        self.state.size = None;
        self.state.draw(&qh).expect("paint the window");
        self.settle(journey);
    }

    /// Buffers committed so far.
    pub fn commits(&self) -> u32 {
        self.state.commits
    }

    /// Buffers the compositor released, which it does once their commit applied.
    pub fn released(&self) -> u32 {
        self.state.released
    }

    /// Serves compositor and painter until `ready` holds. While a compositor wakeup
    /// is pending (a worker thread finished) the clock stays frozen; when none comes
    /// within one frame of real time the clock advances one frame. Fails after 4 s
    /// of virtual time.
    pub fn until(
        &mut self,
        journey: &mut Journey,
        what: &str,
        mut ready: impl FnMut(&mut Journey, &Self) -> bool,
    ) {
        let mut waited = Duration::ZERO;
        self.settle(journey);

        while !ready(journey, self) {
            if waited > WAIT_LIMIT {
                let shot = journey.shot("timeout");
                panic!(
                    "waiting for {what}: timed out after {WAIT_LIMIT:?}; last frame {}",
                    shot.display()
                );
            }

            let busy = wait_readable(journey.wakeups(), FRAME).expect("wait for wakeups");
            let step = if busy { Duration::ZERO } else { FRAME };
            waited += step;
            journey.advance(step);
            self.dispatch().expect("painter dispatch");
        }
    }

    /// Serves compositor and painter until a `wl_display.sync` round trip completes.
    pub fn settle(&mut self, journey: &mut Journey) {
        self.syncs += 1;
        let sync = self.syncs;
        self.connection.display().sync(&self.queue.handle(), sync);

        for _ in 0..SETTLE_LIMIT {
            self.dispatch().expect("painter dispatch");
            journey.advance(Duration::ZERO);
            self.dispatch().expect("painter dispatch");

            if self.state.synced >= sync {
                return;
            }
        }

        panic!("the painter's round trip did not complete");
    }

    fn dispatch(&mut self) -> io::Result<()> {
        flush(&self.connection)?;

        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(io::Error::other(error)),
            }
        }

        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(io::Error::other)?;

        flush(&self.connection)
    }
}

fn flush(connection: &Connection) -> io::Result<()> {
    match connection.flush() {
        Ok(()) => Ok(()),
        Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
        Err(error) => Err(io::Error::other(error)),
    }
}

/// XRGB pixel at `(x, y)` for `seed`: diagonal colour ramps, so no row or column is
/// uniform and seeds differ by far more than filtering moves a channel.
pub fn pattern(x: i32, y: i32, seed: u8) -> u32 {
    let seed = i32::from(seed) * 85;
    let red = (x + seed) & 0xff;
    let green = (y * 2 + seed) & 0xff;
    let blue = (x + y + seed * 2) & 0xff;

    (red << 16 | green << 8 | blue) as u32
}

/// Share (0.0-1.0) of the pixels in the middle half of `content` (a window's
/// content rect) that show [`pattern`] `seed` within `tolerance` per channel.
pub fn shows(frame: &crate::Frame, content: [i32; 4], seed: u8, tolerance: u8) -> f64 {
    use crate::Pixels;
    let [x, y, w, h] = content;
    let area = [x + w / 4, y + h / 4, w / 2, h / 2];
    let (mut matching, mut total) = (0usize, 0usize);

    for (column, row, pixel) in frame.pixels(area) {
        let expected = crate::frame::rgb(pattern(column - x, row - y, seed));
        matching += usize::from(crate::frame::distance(pixel, expected) <= tolerance);
        total += 1;
    }

    matching as f64 / total.max(1) as f64
}

impl State {
    /// Attaches a pattern buffer when the size changed (or a paint cleared it) and
    /// commits; a configure of unchanged size only commits, without drawing.
    fn draw(&mut self, qh: &QueueHandle<Self>) -> io::Result<()> {
        let size = match self.pending {
            (0, _) | (_, 0) => (400, 300),
            size => size,
        };
        let surface = self.surface.as_ref().expect("painter surface");

        if self.size != Some(size) {
            let buffer = buffer(self.shm.as_ref().expect("wl_shm"), qh, size, self.seed)?;
            surface.attach(Some(&buffer), 0, 0);
            surface.damage_buffer(0, 0, size.0, size.1);
            self.size = Some(size);
            self.commits += 1;
        }

        surface.commit();

        Ok(())
    }
}

fn buffer(
    shm: &wl_shm::WlShm,
    qh: &QueueHandle<State>,
    (w, h): (i32, i32),
    seed: u8,
) -> io::Result<WlBuffer> {
    let path = std::env::temp_dir().join(format!("journey-painter-{}", std::process::id()));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);

    for y in 0..h {
        for x in 0..w {
            pixels.extend_from_slice(&pattern(x, y, seed).to_le_bytes());
        }
    }

    file.write_all(&pixels)?;
    let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
    let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, qh, ());
    pool.destroy();

    Ok(buffer)
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };

        match interface.as_str() {
            "wl_compositor" => state.compositor = Some(registry.bind(name, version.min(6), qh, ())),
            "wl_shm" => state.shm = Some(registry.bind(name, 1, qh, ())),
            "xdg_wm_base" => state.wm_base = Some(registry.bind(name, version.min(6), qh, ())),
            _ => {}
        }
    }
}

impl Dispatch<WlCallback, u32> for State {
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

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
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

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            state.draw(qh).expect("answer configure");
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event {
            state.pending = (width, height);
        }
    }
}

delegate_noop!(State: ignore WlCompositor);
delegate_noop!(State: ignore WlSurface);
delegate_noop!(State: ignore WlShmPool);

impl Dispatch<WlBuffer, ()> for State {
    fn event(
        state: &mut Self,
        buffer: &WlBuffer,
        event: wayland_client::protocol::wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wayland_client::protocol::wl_buffer::Event::Release = event {
            state.released += 1;
            buffer.destroy();
        }
    }
}
delegate_noop!(State: ignore wl_shm::WlShm);
