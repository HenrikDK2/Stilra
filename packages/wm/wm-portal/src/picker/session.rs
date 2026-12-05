//! Wayland state of the picker: globals, input devices and the event list
//! `Host` turns into model changes. Protocol glue only.
use super::{
    feed::Feed,
    surface::Kind,
    thumbs::Thumbs,
    ui::input::{Key, Pointer},
};

use stilra_wlclient::{Scale, ScaleHandler, Scaling, Seat};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
        wl_shm::WlShm,
        wl_shm_pool::WlShmPool,
        wl_surface::{self, WlSurface},
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::ZwlrLayerShellV1,
    zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
};

/// What happened since the last `Host` step.
#[derive(Debug)]
pub enum Event {
    Configure(Kind, i32, i32, u32),
    Closed(Kind),
    /// The surface entered an output (`State::output_of` knows it).
    Entered(Kind),
    Released(Kind),
    /// The compositor prefers a new scale for the surface: repaint at its size.
    Scale,
    BufferScale(Kind, WlSurface, i32),
    Key(Kind, Key),
    Pointer(Kind, Pointer),
}

pub struct OutputName {
    pub proxy: WlOutput,
    pub name: String,
}

#[derive(Default)]
pub struct Globals {
    pub compositor: Option<WlCompositor>,
    pub shm: Option<WlShm>,
    pub shell: Option<ZwlrLayerShellV1>,
    pub outputs: Vec<OutputName>,
    pub scaling: Scaling,
}

#[derive(Default)]
pub struct State {
    pub globals: Globals,
    pub events: Vec<Event>,
    pub feed: Feed,
    pub thumbs: Thumbs,
    /// Output each overlay surface last entered.
    pub entered: Vec<(Kind, String)>,
    pub seat: Seat<Kind>,
}

impl State {
    pub fn output_of(&self, kind: Kind) -> Option<&str> {
        self.entered
            .iter()
            .rev()
            .find(|(entered, _)| *entered == kind)
            .map(|(_, name)| name.as_str())
    }

    pub fn ready(&self) -> bool {
        let globals = &self.globals;

        globals.compositor.is_some() && globals.shm.is_some() && globals.shell.is_some()
    }
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        let globals = &mut state.globals;

        match interface.as_str() {
            "wl_compositor" => {
                globals.compositor = Some(registry.bind(name, version.min(6), queue, ()))
            }
            "wl_shm" => globals.shm = Some(registry.bind(name, 1, queue, ())),
            "wp_fractional_scale_manager_v1"
                if std::env::var_os("WM_TEST_PORTAL_INTEGER_SCALE").is_none() =>
            {
                globals
                    .scaling
                    .set_fractional_manager(registry.bind(name, 1, queue, ()))
            }
            "wp_viewporter" => globals
                .scaling
                .set_viewporter(registry.bind(name, 1, queue, ())),
            "zwlr_layer_shell_v1" => {
                globals.shell = Some(registry.bind(name, version.min(4), queue, ()))
            }
            "wl_seat" => state
                .seat
                .attach(registry.bind(name, version.min(5), queue, ())),
            "wl_output" if version >= 4 => {
                let proxy = registry.bind(name, 4, queue, ());

                globals.outputs.push(OutputName {
                    proxy,
                    name: String::new(),
                });
            }
            _ => {}
        }
    }
}

stilra_wlclient::delegate_scaling!(State);

impl ScaleHandler for State {
    type Key = Kind;

    fn scale_changed(&mut self, _: Kind, _: Scale) {
        self.events.push(Event::Scale);
    }
}

macro_rules! ignore_events {
    ($($proxy:ty),*) => {$(
        impl Dispatch<$proxy, ()> for State {
            fn event(
                _: &mut Self,
                _: &$proxy,
                _: <$proxy as wayland_client::Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}

ignore_events!(WlCompositor, WlShm, WlShmPool, ZwlrLayerShellV1);

impl Dispatch<WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event
            && let Some(known) = state
                .globals
                .outputs
                .iter_mut()
                .find(|known| &known.proxy == output)
        {
            known.name = name;
        }
    }
}

impl Dispatch<WlSurface, Kind> for State {
    fn event(
        state: &mut Self,
        surface: &WlSurface,
        event: wl_surface::Event,
        kind: &Kind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = event {
            state
                .events
                .push(Event::BufferScale(*kind, surface.clone(), factor));
        }

        if let wl_surface::Event::Enter { output } = event
            && let Some(known) = state
                .globals
                .outputs
                .iter()
                .find(|known| known.proxy == output)
        {
            state.entered.push((*kind, known.name.clone()));
            state.events.push(Event::Entered(*kind));
        }
    }
}

impl Dispatch<WlBuffer, Kind> for State {
    fn event(
        state: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        kind: &Kind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.events.push(Event::Released(*kind));
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, Kind> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        kind: &Kind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                state
                    .events
                    .push(Event::Configure(*kind, width as i32, height as i32, serial));
            }
            zwlr_layer_surface_v1::Event::Closed => state.events.push(Event::Closed(*kind)),
            _ => {}
        }
    }
}
