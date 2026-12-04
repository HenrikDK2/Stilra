//! Wayland event handlers. Each updates `State` and the affected `Screen`.

use crate::{State, screen::Screen};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_output, wl_region, wl_registry, wl_shm,
        wl_shm_pool, wl_surface,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

/// Highest wl_output version used (name and release events).
const MAX_OUTPUT_VERSION: u32 = 4;

/// Highest wl_compositor version used.
const MAX_COMPOSITOR_VERSION: u32 = 4;

/// wl_shm version used; later versions add nothing needed here.
const SHM_VERSION: u32 = 1;

/// Highest layer shell version used.
const MAX_LAYER_SHELL_VERSION: u32 = 4;

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_region::WlRegion);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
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
                    let output = registry.bind(name, version.min(MAX_OUTPUT_VERSION), queue, name);
                    state.screens.insert(name, Screen::new(output));
                }
                "wl_compositor" => {
                    let version = version.min(MAX_COMPOSITOR_VERSION);
                    state.compositor = Some(registry.bind(name, version, queue, ()));
                }
                "wl_shm" => state.shm = Some(registry.bind(name, SHM_VERSION, queue, ())),
                "zwlr_layer_shell_v1" => {
                    let version = version.min(MAX_LAYER_SHELL_VERSION);
                    state.shell = Some(registry.bind(name, version, queue, ()));
                }
                _ => (),
            },
            wl_registry::Event::GlobalRemove { name } => {
                state.screens.remove(&name);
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

        match event {
            wl_output::Event::Name { name } if screen.name != name => {
                screen.name = name;
                screen.reset();
            }
            wl_output::Event::Scale { factor } if factor > 0 && screen.scale != factor => {
                screen.scale = factor;
                screen.reset();
            }
            _ => (),
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, u32> for State {
    fn event(
        state: &mut Self,
        role: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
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
                role.ack_configure(serial);

                if screen.logical != (width, height) {
                    screen.logical = (width, height);
                    screen.reset();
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

/// Frame callbacks are keyed by output id and the generation that requested them.
impl Dispatch<wl_callback::WlCallback, (u32, u64)> for State {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        (id, generation): &(u32, u64),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(screen) = state.screens.get_mut(id)
            && screen.generation == *generation
        {
            screen.frame_ready = true;
        }
    }
}
