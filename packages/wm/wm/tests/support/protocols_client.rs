//! Client convenience protocols for the interaction flows: one small XRGB
//! toplevel plus the protocol a mode exercises.
//!
//! `proto-cursor`: asks for `text` before pointer focus (ignored), prints
//! `cursor ready`, then on pointer enter sets `text` and `wait`, prints
//! `cursor shaped` and exits after an invalid shape is rejected.
//! `proto-geometry`: `geometry_client.rs`; `proto-cursor-surface`: `cursor_surface_client.rs`.
use super::*;
use wayland_client::WEnum;
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1 as lock_manager, ext_session_lock_surface_v1 as lock_surface,
    ext_session_lock_v1 as lock,
};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1 as shape_device, wp_cursor_shape_manager_v1 as shape_manager,
};
use wayland_protocols::wp::pointer_constraints::zv1::client::{
    zwp_confined_pointer_v1 as confined, zwp_locked_pointer_v1 as locked,
    zwp_pointer_constraints_v1 as constraints,
};

use super::{
    activation_client, cursor_surface_client, decoration_client, dialog_client, geometry_client,
    icon_client, idle_client, ime_client,
};

#[derive(Default)]
pub(super) struct Probe {
    pub(super) configured: bool,
    /// Serial of the latest pointer enter.
    pub(super) entered: Option<u32>,
    pub(super) dnd: toplevel_drag_client::Events,
    /// Print pointer enter, motion and leave on stderr.
    pub(super) pointer_trace: bool,
    /// Surface with keyboard focus.
    pub(super) keyboard: Option<wl_surface::WlSurface>,
    /// Name from the latest activation token `done`.
    pub(super) token: Option<String>,
    pub(super) activation_frames: usize,
    /// Begin counting configures without acknowledging them after the window maps.
    held_configures: Option<usize>,
    app_id: Option<&'static str>,
    /// Sizes from `xdg_toplevel_icon_manager_v1.icon_size`.
    pub(super) icon_sizes: Vec<i32>,
    /// Input method flow clients: `ime_client.rs`.
    pub(super) ime: ime_client::Events,
}

/// A mapped 64x64 toplevel; returns its surface once the first buffer is committed.
pub(super) fn map_window(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
) -> Result<
    (
        wl_surface::WlSurface,
        xdg_toplevel::XdgToplevel,
        std::fs::File,
    ),
    Box<dyn std::error::Error>,
> {
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=1, ())?;
    let surface = compositor.create_surface(q, ());
    let xdg = base.get_xdg_surface(&surface, q, ());
    let toplevel = xdg.get_toplevel(q, ());

    if let Some(app_id) = probe.app_id {
        toplevel.set_app_id(app_id.into());
    }

    surface.commit();

    while !probe.configured {
        queue.blocking_dispatch(probe)?;
    }

    let format = wl_shm::Format::Xrgb8888;
    let (buffer, file) = harness::solid_buffer(globals, q, 64, 64, format, 0x0050_5050)?;
    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, 64, 64);
    surface.commit();
    queue.roundtrip(probe)?;

    Ok((surface, toplevel, file))
}

pub(super) fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let (conn, globals, mut queue) = harness::connect::<Probe>()?;
    let mut probe = Probe::default();

    match mode {
        "proto-cursor" => cursor(&conn, &globals, &mut queue, &mut probe),
        "proto-pointer-constraint" => duplicate_constraint(&conn, &globals, &mut queue, &mut probe),
        "proto-resize-held" => held_resize(&globals, &mut queue, &mut probe),
        "proto-lock-duplicate" | "proto-lock-role" => {
            invalid_lock(&conn, &globals, &mut queue, &mut probe, mode)
        }
        "proto-geometry" => geometry_client::run(&globals, &mut queue, &mut probe),
        "proto-cursor-surface" => cursor_surface_client::run(&globals, &mut queue, &mut probe),
        "proto-activate" => activation_client::run(&globals, &mut queue, &mut probe, false),
        "proto-activate-expired" => activation_client::expired(&globals, &mut queue, &mut probe),
        "proto-urgent" => activation_client::run(&globals, &mut queue, &mut probe, true),
        "proto-decoration" => decoration_client::run(&conn, &globals, &mut queue, &mut probe),
        "proto-dialog" => dialog_client::run(&conn, &globals, &mut queue, &mut probe),
        "proto-toplevel-drag" => toplevel_drag_client::run(&globals, &mut queue, &mut probe),
        "proto-bell" | "proto-bell-output" => {
            bell_client::run(&globals, &mut queue, &mut probe, mode == "proto-bell")
        }
        "proto-export" => foreign_export_client::run(&globals, &mut queue, &mut probe),
        "proto-activate-env" => activation_client::env(&globals, &mut queue, &mut probe),
        "proto-icon" | "proto-icon-retire" => icon_client::run(
            &conn,
            &globals,
            &mut queue,
            &mut probe,
            mode == "proto-icon-retire",
        ),
        "proto-idle-notify" => idle_client::notify(&globals, &mut queue, &mut probe),
        "proto-idle-inhibit" => idle_client::inhibit(&globals, &mut queue, &mut probe),
        "proto-output-power" => idle_client::output_power(&globals, &mut queue, &mut probe),
        "proto-text-input" => ime_client::text_input(&globals, &mut queue, &mut probe),
        "proto-text-input-focus" => ime_client::focus_pairs(&globals, &mut queue, &mut probe),
        "proto-input-method" => ime_client::input_method(&globals, &mut queue, &mut probe),
        "proto-input-method-second" => ime_client::second_method(&globals, &mut queue, &mut probe),
        _ => Err(format!("unknown mode {mode}").into()),
    }
}

fn held_resize(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    probe.app_id = Some("resize-held");
    let (_surface, _role, _file) = map_window(globals, queue, probe)?;
    probe.held_configures = Some(0);
    eprintln!("resize ready");

    while probe.held_configures == Some(0) {
        queue.blocking_dispatch(probe)?;
    }

    eprintln!("resize offered");
    let mut command = String::new();
    assert_ne!(std::io::stdin().read_line(&mut command)?, 0);
    queue.roundtrip(probe)?;
    assert_eq!(probe.held_configures, Some(1));

    Ok(())
}

fn duplicate_constraint(
    conn: &Connection,
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let pointer = seat.get_pointer(q, ());
    let manager: constraints::ZwpPointerConstraintsV1 = globals.bind(q, 1..=1, ())?;
    let (surface, _role, _file) = map_window(globals, queue, probe)?;
    let lifetime = constraints::Lifetime::Persistent;
    let _locked = manager.lock_pointer(&surface, &pointer, None, lifetime, q, ());
    queue.roundtrip(probe)?;
    let _confined = manager.confine_pointer(&surface, &pointer, None, lifetime, q, ());
    assert!(queue.roundtrip(probe).is_err());
    let error = conn.protocol_error().ok_or("no protocol error")?;
    assert_eq!(error.code, constraints::Error::AlreadyConstrained as u32);
    assert_eq!(error.object_interface, "zwp_pointer_constraints_v1");

    Ok(())
}

fn invalid_lock(
    conn: &Connection,
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
    mode: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let output: wl_output::WlOutput = globals.bind(q, 1..=4, ())?;
    let manager: lock_manager::ExtSessionLockManagerV1 = globals.bind(q, 1..=1, ())?;
    let (window, _role, _file) = map_window(globals, queue, probe)?;
    let lock = manager.lock(q, ());
    queue.roundtrip(probe)?;

    let expected = if mode == "proto-lock-duplicate" {
        let surface = compositor.create_surface(q, ());
        lock.get_lock_surface(&surface, &output, q, ());
        queue.roundtrip(probe)?;
        let second = compositor.create_surface(q, ());
        lock.get_lock_surface(&second, &output, q, ());
        lock::Error::DuplicateOutput
    } else {
        lock.get_lock_surface(&window, &output, q, ());
        lock::Error::Role
    };

    assert!(queue.roundtrip(probe).is_err());
    let error = conn.protocol_error().ok_or("no protocol error")?;
    assert_eq!(error.code, expected as u32);
    assert_eq!(error.object_interface, "ext_session_lock_v1");

    Ok(())
}

fn cursor(
    conn: &Connection,
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let pointer = seat.get_pointer(q, ());
    let manager: shape_manager::WpCursorShapeManagerV1 = globals.bind(q, 1..=2, ())?;
    let device = manager.get_pointer(&pointer, q, ());
    let _window = map_window(globals, queue, probe)?;

    // No pointer focus yet: the wm ignores this.
    device.set_shape(0, shape_device::Shape::Text);
    queue.roundtrip(probe)?;
    eprintln!("cursor ready");

    let serial = loop {
        if let Some(serial) = probe.entered {
            break serial;
        }

        queue.blocking_dispatch(probe)?;
    };

    device.set_shape(serial, shape_device::Shape::Text);
    device.set_shape(serial, shape_device::Shape::Wait);
    queue.roundtrip(probe)?;
    eprintln!("cursor shaped");

    // Shape values past the bound version are a protocol error.
    let raw = shape_device::Request::SetShape {
        serial,
        shape: WEnum::Unknown(99),
    };

    conn.send_request(&device, raw, None)?;
    assert!(queue.roundtrip(probe).is_err());

    let error = conn.protocol_error().ok_or("no protocol error")?;
    assert_eq!(error.code, shape_device::Error::InvalidShape as u32);

    Ok(())
}

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface_x,
                surface_y,
                ..
            } => {
                probe.entered = Some(serial);

                if probe.pointer_trace {
                    eprintln!("pointer enter {surface_x:.2} {surface_y:.2}");
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } if probe.pointer_trace => eprintln!("pointer motion {surface_x:.2} {surface_y:.2}"),
            wl_pointer::Event::Leave { .. } if probe.pointer_trace => eprintln!("pointer leave"),
            wl_pointer::Event::Button {
                serial,
                state: WEnum::Value(wl_pointer::ButtonState::Pressed),
                ..
            } => probe.dnd.pressed = Some(serial),
            _ => {}
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Probe {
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

impl Dispatch<xdg_surface::XdgSurface, ()> for Probe {
    fn event(
        probe: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            if let Some(count) = &mut probe.held_configures {
                *count += 1;
            } else {
                xdg.ack_configure(serial);
            }
            probe.configured = true;
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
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

delegate_noop!(Probe: ignore wl_compositor::WlCompositor);
delegate_noop!(Probe: ignore wl_surface::WlSurface);
delegate_noop!(Probe: ignore wl_shm::WlShm);
delegate_noop!(Probe: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Probe: ignore wl_buffer::WlBuffer);
delegate_noop!(Probe: ignore wl_seat::WlSeat);
delegate_noop!(Probe: ignore xdg_toplevel::XdgToplevel);
delegate_noop!(Probe: ignore shape_manager::WpCursorShapeManagerV1);
delegate_noop!(Probe: ignore shape_device::WpCursorShapeDeviceV1);
delegate_noop!(Probe: ignore constraints::ZwpPointerConstraintsV1);
delegate_noop!(Probe: ignore locked::ZwpLockedPointerV1);
delegate_noop!(Probe: ignore confined::ZwpConfinedPointerV1);
delegate_noop!(Probe: ignore lock_manager::ExtSessionLockManagerV1);
delegate_noop!(Probe: ignore lock::ExtSessionLockV1);
delegate_noop!(Probe: ignore lock_surface::ExtSessionLockSurfaceV1);
