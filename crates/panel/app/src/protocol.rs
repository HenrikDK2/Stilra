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
        s: &mut Self,
        r: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        match e {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                "wl_output" => {
                    let out = r.bind(name, version.min(4), q, name);
                    s.screens.insert(name, Screen::new(out));
                }
                "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), q, ())),
                "wl_seat" if s.seat.is_none() => {
                    s.seat_name = Some(name);
                    s.seat = Some(r.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), q, ()))
                }
                "wl_shm" => s.shm = Some(r.bind(name, 1, q, ())),
                "zwlr_layer_shell_v1" => s.shell = Some(r.bind(name, version.min(4), q, ())),
                _ => (),
            },
            wl_registry::Event::GlobalRemove { name } => {
                s.screens.remove(&name);
                if s.seat_name == Some(name) {
                    s.remove_seat();
                }
            }
            _ => (),
        }
    }
}
impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        s: &mut Self,
        _: &wl_output::WlOutput,
        e: wl_output::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = s.screens.get_mut(id) else {
            return;
        };
        if let wl_output::Event::Scale { factor } = e
            && factor > 0
            && o.scale != factor
        {
            o.scale = factor;
            o.reset();
        }
    }
}
impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, u32> for State {
    fn event(
        s: &mut Self,
        r: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        e: zwlr_layer_surface_v1::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(o) = s.screens.get_mut(id) else {
            return;
        };
        match e {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                r.ack_configure(serial);
                if o.logical != (width, height) {
                    o.logical = (width, height);
                    o.reset();
                }
            }
            zwlr_layer_surface_v1::Event::Closed => {
                s.screens.remove(id);
            }
            _ => (),
        }
    }
}
impl Dispatch<wl_buffer::WlBuffer, u32> for State {
    fn event(
        s: &mut Self,
        b: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(o) = s.screens.get_mut(id) {
            o.release(b);
        }
    }
}

impl Dispatch<wayland_client::protocol::wl_callback::WlCallback, ()> for State {
    fn event(
        _: &mut Self,
        _: &wayland_client::protocol::wl_callback::WlCallback,
        _: wayland_client::protocol::wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("panel-frame-ready");
    }
}
