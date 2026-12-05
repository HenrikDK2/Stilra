use crate::{State, screen::Screen};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_output, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool,
        wl_surface,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_region::WlRegion);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);
impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        object: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                "wl_output" => {
                    let out = object.bind(name, version.min(4), queue, name);
                    state.screens.insert(name, Screen::new(out));
                }
                "wl_compositor" => {
                    state.compositor = Some(object.bind(name, version.min(4), queue, ()))
                }
                "wl_seat" if !state.seat.is_attached() => {
                    state.seat_name = Some(name);
                    let seat =
                        object.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), queue, ());
                    state.desktop.set_seat(seat.clone());
                    state.seat.attach(seat)
                }
                "wl_shm" => state.shm = Some(object.bind(name, 1, queue, ())),
                "ext_background_effect_manager_v1" => {
                    state.blur.manager = Some(object.bind(name, 1, queue, ()))
                }
                "wp_fractional_scale_manager_v1" => state
                    .scaling
                    .set_fractional_manager(object.bind(name, 1, queue, ())),
                "wp_viewporter" => state
                    .scaling
                    .set_viewporter(object.bind(name, 1, queue, ())),
                "xdg_wm_base" => state.xdg = Some(object.bind(name, 1, queue, ())),
                "zwlr_layer_shell_v1" => {
                    state.shell = Some(object.bind(name, version.min(4), queue, ()))
                }
                _ => crate::desktop::bind(state, object, name, &interface, version, queue),
            },
            wl_registry::Event::GlobalRemove { name } => {
                state.screens.remove(&name);

                if state.seat_name == Some(name) {
                    stilra_wlclient::seat::remove(state);
                    state.seat_name = None;
                }
            }
            _ => (),
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(screen) = state.screens.get_mut(id) else {
            return;
        };

        if let wl_output::Event::Mode {
            flags: wayland_client::WEnum::Value(flags),
            width,
            ..
        } = event
            && flags.contains(wl_output::Mode::Current)
        {
            screen.output_width = width;
        }

        if let wl_output::Event::Scale { factor } = event
            && factor > 0
        {
            screen.set_output_scale(factor);
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, u32> for State {
    fn event(
        state: &mut Self,
        object: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(screen) = state.screens.get_mut(id) else {
            return;
        };

        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                object.ack_configure(serial);

                if width == 72
                    && screen.drawer.is_none()
                    && screen.logical.0 > 72
                    && wayland_client::Proxy::version(object) >= 4
                {
                    object.set_keyboard_interactivity(
                        zwlr_layer_surface_v1::KeyboardInteractivity::OnDemand,
                    );
                }

                if screen.logical != (width, height) {
                    screen.set_logical_size(width, height);
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.screens.remove(id);
            }
            _ => (),
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, u32> for State {
    fn event(
        state: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(screen) = state.screens.get_mut(id) {
            screen.release(buffer);
        }
    }
}

/// Frame callback of a detail card animation step; its arrival wakes the main loop,
/// which paints the next step.
pub struct CardFrame;

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, CardFrame> for State {
    fn event(
        _: &mut Self,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        _: &CardFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// Frame callback of a popup commit, requested in measure mode only.
pub struct PopupFrame;

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, PopupFrame> for State {
    fn event(
        _: &mut Self,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        _: &PopupFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("popup-frame-ready");
    }
}

/// A measured commit and the drawer edge it painted, if any.
pub struct MeasuredFrame(pub Option<i32>);

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, MeasuredFrame> for State {
    fn event(
        _: &mut Self,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        frame: &MeasuredFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("panel-frame-ready");

        if let Some(y) = frame.0 {
            eprintln!("drawer-glass {y}");
        }
    }
}
