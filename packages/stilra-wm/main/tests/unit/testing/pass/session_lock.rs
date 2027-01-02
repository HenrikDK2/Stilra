//! A session lock client on the pass harness that records `locked`.

use std::os::unix::net::UnixStream;
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1 as Manager;
use wayland_protocols::ext::session_lock::v1::client::ext_session_lock_v1::{
    ExtSessionLockV1 as Lock, {self as lock},
};
use wayland_server::Display;
use wm_gpu_frame::direct::DirectState;
use wm_state::State;

#[derive(Default)]
pub(crate) struct Events {
    manager: Option<u32>,
    pub(crate) locked: usize,
    pub(crate) finished: usize,
}

pub(crate) struct LockPeer {
    pub(crate) display: Display<State>,
    pub(crate) state: State,
    connection: Option<Connection>,
    socket: UnixStream,
    queue: EventQueue<Events>,
    pub(crate) events: Events,
    registry: wl_registry::WlRegistry,
    pub(crate) lock: Option<Lock>,
}

impl LockPeer {
    pub(crate) fn new() -> Self {
        let (harness, stream) = stilra_journey::testing::PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let socket = stream.try_clone().unwrap();
        let connection = Connection::from_socket(stream).unwrap();
        let queue = connection.new_event_queue();
        let registry = connection.display().get_registry(&queue.handle(), ());
        let mut peer = Self {
            display,
            state,
            connection: Some(connection),
            socket,
            queue,
            events: Events::default(),
            registry,
            lock: None,
        };
        peer.pump();
        peer
    }

    /// Requests the lock; the compositor hides the desktop at once.
    pub(crate) fn lock(&mut self) {
        let name = self.events.manager.expect("session lock global");
        let manager: Manager = self.registry.bind(name, 1, &self.queue.handle(), ());
        self.lock = Some(manager.lock(&self.queue.handle(), ()));
        self.pump();
    }

    /// The client disconnects without unlocking.
    pub(crate) fn disconnect(&mut self) {
        self.connection = None;
        self.socket.shutdown(std::net::Shutdown::Both).unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
    }

    /// Composes one frame of the current scene; returns its sequence.
    pub(crate) fn compose(&mut self) -> u64 {
        self.state.prepare_present();
        self.state.clock.seq += 1;
        self.state.clock.seq
    }

    /// Exchanges pending requests and events; reports a protocol error.
    pub(crate) fn try_pump(&mut self) -> Result<(), String> {
        let Some(connection) = &self.connection else {
            return Ok(());
        };
        connection.flush().map_err(|error| error.to_string())?;
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.display.flush_clients().unwrap();
        stilra_journey::testing::wayland::dispatch_available(&mut self.queue, &mut self.events)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn pump(&mut self) {
        self.try_pump().unwrap();
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Events {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
            && interface == "ext_session_lock_manager_v1"
        {
            state.manager = Some(name);
        }
    }
}

wayland_client::delegate_noop!(Events: ignore Manager);

impl Dispatch<Lock, ()> for Events {
    fn event(
        state: &mut Self,
        _: &Lock,
        event: lock::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            lock::Event::Locked => state.locked += 1,
            lock::Event::Finished => state.finished += 1,
            _ => {}
        }
    }
}
