//! An in-process toplevel whose pixels the case paints (`paint(width, height)` gives
//! XRGB words), optionally fullscreen, optionally asking for a cursor shape on pointer
//! enter. The flow-client stand-ins (`scale-gradient`, Seek's text field) without a
//! child process: every request is served at a known virtual time.

use std::{io::Write, os::fd::AsFd, os::unix::net::UnixStream, time::Duration};
use stilra_journey::{Control, Journey};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
    },
};

use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{self as device, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

pub type Paint = Box<dyn Fn(i32, i32) -> Vec<u32>>;

pub struct Window {
    connection: Connection,
    queue: EventQueue<State>,
    pub state: State,
}

pub struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    shapes: Option<WpCursorShapeManagerV1>,
    device: Option<WpCursorShapeDeviceV1>,
    surface: Option<wl_surface::WlSurface>,
    pending: Option<(i32, i32)>,
    /// Size of the attached buffer once the window drew.
    pub drawn: Option<(i32, i32)>,
    /// Pointer enters answered with the cursor shape.
    pub shaped: usize,
    paint: Paint,
    shape: Option<device::Shape>,
}

impl Window {
    /// Connects and maps a toplevel `app_id`; returns once it drew its first buffer.
    pub fn open(
        journey: &mut Journey,
        app_id: &str,
        fullscreen: bool,
        shape: Option<device::Shape>,
        paint: Paint,
    ) -> Self {
        let stream: UnixStream = journey.connect_external();
        stream.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(stream).expect("window connection");
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let state = State {
            compositor: None,
            shm: None,
            wm_base: None,
            seat: None,
            shapes: None,
            device: None,
            surface: None,
            pending: None,
            drawn: None,
            shaped: 0,
            paint,
            shape,
        };

        let mut window = Self {
            connection,
            queue,
            state,
        };

        window.pump(journey);
        window.pump(journey);
        let qh = window.queue.handle();
        let state = &mut window.state;
        let surface = state
            .compositor
            .as_ref()
            .expect("wl_compositor")
            .create_surface(&qh, ());
        let wm_base = state.wm_base.as_ref().expect("xdg_wm_base");
        let toplevel = wm_base
            .get_xdg_surface(&surface, &qh, ())
            .get_toplevel(&qh, ());
        toplevel.set_app_id(app_id.into());

        if fullscreen {
            toplevel.set_fullscreen(None);
        }

        if let (Some(seat), Some(shapes)) = (&state.seat, &state.shapes) {
            let pointer = seat.get_pointer(&qh, ());
            state.device = Some(shapes.get_pointer(&pointer, &qh, ()));
        }

        surface.commit();
        state.surface = Some(surface);
        window.until(journey, "the window to draw", |state| state.drawn.is_some());

        window
    }

    /// Flushes requests, lets the compositor serve them (no time passes), runs replies.
    pub fn pump(&mut self, journey: &mut Journey) {
        let _ = self.connection.flush();
        journey.advance(Duration::ZERO);

        if let Some(guard) = self.queue.prepare_read() {
            let _ = guard.read();
        }

        self.queue.dispatch_pending(&mut self.state).unwrap();
        let _ = self.connection.flush();
        journey.advance(Duration::ZERO);
    }

    /// Pumps, advancing one frame at a time, until `ready`; fails after 4 s virtual.
    pub fn until(&mut self, journey: &mut Journey, what: &str, ready: impl Fn(&State) -> bool) {
        for _ in 0..480 {
            self.pump(journey);

            if ready(&self.state) {
                return;
            }

            journey.frames(1);
        }

        panic!("waiting for {what}: timed out after 4 s");
    }
}

fn buffer(state: &State, qh: &QueueHandle<State>, (w, h): (i32, i32)) -> wl_buffer::WlBuffer {
    let pixels: Vec<u8> = (state.paint)(w, h)
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    assert_eq!(pixels.len(), (w * h * 4) as usize, "paint covers {w}x{h}");
    let path = std::env::temp_dir().join(format!("journey-window-{}-{w}x{h}", std::process::id()));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    file.write_all(&pixels).unwrap();
    let shm = state.shm.as_ref().expect("wl_shm");
    let pool = shm.create_pool(file.as_fd(), pixels.len() as i32, qh, ());
    let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, qh, ());
    pool.destroy();

    buffer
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
            "wl_seat" => state.seat = Some(registry.bind(name, version.min(7), qh, ())),
            "wp_cursor_shape_manager_v1" => state.shapes = Some(registry.bind(name, 1, qh, ())),
            _ => {}
        }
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
            state.pending = Some((width, height));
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
        let xdg_surface::Event::Configure { serial } = event else {
            return;
        };

        xdg.ack_configure(serial);

        let size = match state.pending.take() {
            Some((w, h)) if w > 0 && h > 0 => (w, h),
            _ => state.drawn.unwrap_or((400, 300)),
        };

        let surface = state.surface.clone().expect("surface");

        if state.drawn != Some(size) {
            surface.attach(Some(&buffer(state, qh, size)), 0, 0);
            surface.damage_buffer(0, 0, size.0, size.1);
            state.drawn = Some(size);
        }

        surface.commit();
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let (wl_pointer::Event::Enter { serial, .. }, Some(device), Some(shape)) =
            (event, &state.device, state.shape)
        {
            device.set_shape(serial, shape);
            state.shaped += 1;
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

pub const TEXT: Option<device::Shape> = Some(device::Shape::Text);
