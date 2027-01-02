//! The compositor `State` and its test clients.

use crate::surface::{self, SurfaceData};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::protocol::wl_callback::WlCallback;
use wayland_server::protocol::wl_surface::WlSurface;
use wayland_server::{Client, Display, Resource};
use wm_core_api::keymap::Mods;
use wm_input::cursor::Source;
use wm_state::{ArrangeHooks, State};
use wm_trace_model::Trace;
use wm_window::init::InitState as _;

/// Nothing below the compositor arranges windows.
const HOOKS: ArrangeHooks = ArrangeHooks {
    full: |_| {},
    focus: |_, _, _| true,
    change_focus: |_, _| {},
    output_id: |_| 0,
    issue_report: |_| {},
    test_flush: |_| {},
    test_pending: |_| false,
};

/// A 1920x1080 output at 120 Hz with nothing registered on the display.
fn bare() -> (Display<State>, State) {
    let signals = stilra_sys::event::Signals::with_shutdown_deadline(Duration::from_secs(2))
        .expect("signals");
    let programs = wm_spawn::Programs::new(
        signals,
        String::new(),
        String::new(),
        "wm-testbed".into(),
        None,
        1,
        Arc::new(wm_window::spawn::PortalPeer),
    )
    .expect("programs");
    let config = wm_settings::config::Config::parse("", Mods::SUPER).expect("default config");
    let display = Display::<State>::new().expect("display");
    let mut state = State::new(
        (1920, 1080),
        programs,
        Trace::new(None, 1 << 12).expect("trace"),
        Mods::SUPER.xkb(),
        config.layouts,
        HOOKS,
    )
    .expect("state");
    state.outputs[0].refresh_mhz = 120_000;

    (display, state)
}

pub struct Scene {
    pub display: Display<State>,
    pub state: State,
    pub clients: Vec<(Client, UnixStream)>,
}

impl Scene {
    #[must_use]
    pub fn new(clients: usize) -> Self {
        let (display, state) = bare();
        let clients = (0..clients).map(|_| connect(&display, &state)).collect();

        Self {
            display,
            state,
            clients,
        }
    }

    pub fn surface(&mut self, client: usize, id: u32) -> usize {
        let obj = self.clients[client]
            .0
            .create_resource::<WlSurface, SurfaceData, State>(
                &self.display.handle(),
                id,
                SurfaceData,
            )
            .expect("surface");
        surface::push(&mut self.state, obj);

        self.state.surfaces.len() - 1
    }

    /// Destroys a server resource as if its client had.
    pub fn destroy(&self, buffer: &WlBuffer) {
        self.display
            .handle()
            .backend_handle()
            .destroy_object::<State>(&buffer.id())
            .expect("destroy");
    }
}

fn connect(display: &Display<State>, state: &State) -> (Client, UnixStream) {
    let (server, stream) = UnixStream::pair().expect("socket pair");
    stream.set_nonblocking(true).expect("nonblocking");
    let origin = wm_capture::policy::Origin::new(&server, &state.consent.policy);
    let client = display
        .handle()
        .insert_client(server, Arc::new(origin))
        .expect("client");

    (client, stream)
}

/// Two role-less surfaces of one client, each with one committed frame callback; the
/// first is the pointer image. The peer keeps the client connected.
#[must_use]
pub fn cursor_state() -> (Display<State>, State, (Client, UnixStream)) {
    let mut scene = Scene::new(1);

    for id in 2..4 {
        let index = scene.surface(0, id);
        let callback = scene.clients[0]
            .0
            .create_resource::<WlCallback, SurfaceData, State>(
                &scene.display.handle(),
                1,
                SurfaceData,
            )
            .expect("callback");
        scene.state.surfaces[index].frames.callbacks.push(callback);
        scene.state.surfaces[index].frames.committed = 1;
    }

    let obj = scene.state.surfaces[0].obj.clone();
    scene.state.pointer.cursor.source = Some(Source {
        surface: Some(obj),
        hotspot: (0, 0),
    });
    let peer = scene.clients.remove(0);

    (scene.display, scene.state, peer)
}
