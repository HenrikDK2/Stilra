//! A full-output layer surface that prints every pointer, gesture, touch and
//! tablet event it receives on stderr, one line each.
use super::*;
mod tablet;
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch,
    zwp_pointer_gesture_swipe_v1 as swipe, zwp_pointer_gestures_v1 as gestures,
};

use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1 as relative_manager, zwp_relative_pointer_v1 as relative,
};

delegate_noop!(Logger: ignore relative_manager::ZwpRelativePointerManagerV1);

impl Dispatch<relative::ZwpRelativePointerV1, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &relative::ZwpRelativePointerV1,
        event: relative::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let relative::Event::RelativeMotion {
            dx,
            dy,
            dx_unaccel,
            dy_unaccel,
            ..
        } = event
        else {
            return;
        };
        eprintln!("relative {dx:.2} {dy:.2} {dx_unaccel:.2} {dy_unaccel:.2}");
    }
}

struct Logger {
    configured: bool,
}

impl Dispatch<wl_touch::WlTouch, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_touch::Event::*;

        match event {
            Down { id, x, y, .. } => eprintln!("touch down {id} {x:.0} {y:.0}"),
            Motion { id, x, y, .. } => eprintln!("touch motion {id} {x:.0} {y:.0}"),
            Up { id, .. } => eprintln!("touch up {id}"),
            Cancel => eprintln!("touch cancel"),
            Frame => eprintln!("touch frame"),
            _ => {}
        }
    }
}

delegate_noop!(Logger: ignore wl_compositor::WlCompositor);
delegate_noop!(Logger: ignore wl_shm::WlShm);
delegate_noop!(Logger: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Logger: ignore wl_buffer::WlBuffer);
delegate_noop!(Logger: ignore wl_surface::WlSurface);
delegate_noop!(Logger: ignore wl_region::WlRegion);
delegate_noop!(Logger: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Logger: ignore wl_subsurface::WlSubsurface);
delegate_noop!(Logger: ignore shell::ZwlrLayerShellV1);
delegate_noop!(Logger: ignore wl_seat::WlSeat);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Logger {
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

impl Dispatch<layer::ZwlrLayerSurfaceV1, ()> for Logger {
    fn event(
        logger: &mut Self,
        role: &layer::ZwlrLayerSurfaceV1,
        event: layer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let layer::Event::Configure { serial, .. } = event {
            role.ack_configure(serial);
            logger.configured = true;
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event::*;

        match event {
            Enter { .. } => eprintln!("enter"),
            Leave { .. } => eprintln!("leave"),
            Motion {
                surface_x,
                surface_y,
                ..
            } => eprintln!("motion {surface_x:.0} {surface_y:.0}"),
            Button { button, state, .. } => {
                let state =
                    if state == wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed) {
                        "down"
                    } else {
                        "up"
                    };

                eprintln!("button {button} {state}");
            }
            Axis { axis, value, .. } => {
                let axis = if axis == wayland_client::WEnum::Value(wl_pointer::Axis::VerticalScroll)
                {
                    "vertical"
                } else {
                    "horizontal"
                };

                eprintln!("axis {axis} {value:.1}");
            }
            AxisSource { axis_source } => {
                let source = match axis_source {
                    wayland_client::WEnum::Value(wl_pointer::AxisSource::Finger) => "finger",
                    wayland_client::WEnum::Value(wl_pointer::AxisSource::Wheel) => "wheel",
                    _ => "other",
                };

                eprintln!("axis_source {source}");
            }
            AxisStop { axis, .. } => {
                let axis = if axis == wayland_client::WEnum::Value(wl_pointer::Axis::VerticalScroll)
                {
                    "vertical"
                } else {
                    "horizontal"
                };

                eprintln!("axis_stop {axis}");
            }
            _ => {}
        }
    }
}

delegate_noop!(Logger: ignore gestures::ZwpPointerGesturesV1);

impl Dispatch<swipe::ZwpPointerGestureSwipeV1, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &swipe::ZwpPointerGestureSwipeV1,
        event: swipe::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            swipe::Event::Begin { fingers, .. } => eprintln!("swipe begin {fingers}"),
            swipe::Event::Update { dx, dy, .. } => eprintln!("swipe update {dx:.0} {dy:.0}"),
            swipe::Event::End { cancelled, .. } => eprintln!("swipe end {}", cancelled != 0),
            _ => {}
        }
    }
}

impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &pinch::ZwpPointerGesturePinchV1,
        event: pinch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            pinch::Event::Begin { fingers, .. } => eprintln!("pinch begin {fingers}"),
            pinch::Event::Update {
                scale, rotation, ..
            } => eprintln!("pinch update {scale:.2} {rotation:.0}"),
            pinch::Event::End { cancelled, .. } => eprintln!("pinch end {}", cancelled != 0),
            _ => {}
        }
    }
}

impl Dispatch<hold::ZwpPointerGestureHoldV1, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &hold::ZwpPointerGestureHoldV1,
        event: hold::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            hold::Event::Begin { fingers, .. } => eprintln!("hold begin {fingers}"),
            hold::Event::End { cancelled, .. } => eprintln!("hold end {}", cancelled != 0),
            _ => {}
        }
    }
}

pub fn run(subsurface: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (connection, globals, mut queue) = harness::connect::<Logger>()?;
    let handle = &queue.handle();
    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(handle, 1..=4, ())?;
    let shell = globals.bind::<shell::ZwlrLayerShellV1, _, _>(handle, 1..=4, ())?;
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(handle, 1..=5, ())?;
    let pointer = seat.get_pointer(handle, ());
    seat.get_touch(handle, ());
    let relative =
        globals.bind::<relative_manager::ZwpRelativePointerManagerV1, _, _>(handle, 1..=1, ())?;
    relative.get_relative_pointer(&pointer, handle, ());
    tablet::bind(&globals, handle, &seat)?;
    let gestures = globals.bind::<gestures::ZwpPointerGesturesV1, _, _>(handle, 1..=3, ())?;
    gestures.get_swipe_gesture(&pointer, handle, ());
    gestures.get_pinch_gesture(&pointer, handle, ());
    gestures.get_hold_gesture(&pointer, handle, ());

    let surface = compositor.create_surface(handle, ());
    let role = shell.get_layer_surface(
        &surface,
        None,
        if subsurface {
            shell::Layer::Overlay
        } else {
            shell::Layer::Top
        },
        "input".into(),
        handle,
        (),
    );
    role.set_anchor(
        layer::Anchor::Left | layer::Anchor::Right | layer::Anchor::Top | layer::Anchor::Bottom,
    );
    let mut logger = Logger { configured: false };
    surface.commit();

    while !logger.configured {
        queue.blocking_dispatch(&mut logger)?;
    }

    let mut file = harness::shm_file(320 * 240 * 4)?;
    file.write_all(&vec![40; 320 * 240 * 4])?;
    let format = wl_shm::Format::Argb8888;
    let buffer = harness::file_buffer(&globals, handle, &file, 320, 240, format)?;

    if subsurface {
        let input = compositor.create_region(handle, ());
        surface.set_input_region(Some(&input));
        input.destroy();

        let manager = globals.bind::<wl_subcompositor::WlSubcompositor, _, _>(handle, 1..=1, ())?;
        let child = compositor.create_surface(handle, ());
        let role = manager.get_subsurface(&child, &surface, handle, ());
        role.set_position(80, 80);

        let mut pixels = harness::shm_file(32 * 32 * 4)?;
        pixels.write_all(&[200; 32 * 32 * 4])?;
        let child_buffer =
            harness::file_buffer(&globals, handle, &pixels, 32, 32, wl_shm::Format::Xrgb8888)?;
        child.attach(Some(&child_buffer), 0, 0);
        child.damage(0, 0, 32, 32);
        child.commit();
    }

    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, 320, 240);
    surface.commit();
    queue.roundtrip(&mut logger)?;
    eprintln!("input ready");

    loop {
        queue.blocking_dispatch(&mut logger)?;
        let _ = &connection;
    }
}
