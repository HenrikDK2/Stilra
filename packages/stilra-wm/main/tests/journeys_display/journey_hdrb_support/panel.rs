//! `wm_panel_v1` from an in-process client: what the panel slider and keys send.

use std::{os::unix::net::UnixStream, time::Duration};
use stilra_journey::{Control, Journey};
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::{self as panel, WmPanelV1};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, protocol::wl_registry};

pub struct Panel {
    connection: Connection,
    queue: EventQueue<Globals>,
    globals: Globals,
}

#[derive(Default)]
struct Globals {
    panel: Option<WmPanelV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Globals {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
            && interface == "wm_panel_v1"
        {
            state.panel = Some(registry.bind(name, 3, qh, ()));
        }
    }
}

impl Dispatch<WmPanelV1, ()> for Globals {
    fn event(
        _: &mut Self,
        _: &WmPanelV1,
        _: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Panel {
    pub fn connect(journey: &mut Journey) -> Self {
        let stream: UnixStream = journey.connect_external();
        stream.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(stream).expect("panel connection");
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut panel = Self {
            connection,
            queue,
            globals: Globals::default(),
        };

        panel.pump(journey);
        panel.pump(journey);
        assert!(panel.globals.panel.is_some(), "wm_panel_v1 is advertised");

        panel
    }

    /// Flushes requests, lets the compositor serve them (no time passes), reads replies.
    fn pump(&mut self, journey: &mut Journey) {
        let _ = self.connection.flush();
        journey.advance(Duration::ZERO);

        if let Some(guard) = self.queue.prepare_read() {
            let _ = guard.read();
        }

        self.queue.dispatch_pending(&mut self.globals).unwrap();
        let _ = self.connection.flush();
    }

    pub fn brightness(&mut self, journey: &mut Journey, percent: u32) {
        self.globals.panel.as_ref().unwrap().set_brightness(percent);
        self.pump(journey);
    }
}
