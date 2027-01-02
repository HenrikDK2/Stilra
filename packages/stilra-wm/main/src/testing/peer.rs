//! One generic nonblocking Wayland test client over a socket pair. A test supplies its
//! event `Probe` (the state its `Dispatch` impls fill); the transport, registry binding and
//! pump are shared.
use std::{
    collections::BTreeMap,
    net::Shutdown,
    os::{fd::AsFd, unix::net::UnixStream},
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, protocol::wl_registry::WlRegistry};

/// A probe that remembers the `name` of every advertised global, by interface.
pub trait Globals {
    fn globals(&self) -> &BTreeMap<String, u32>;
}

/// Implements [`Globals`] and registry-event recording for a probe with a `globals` field.
#[macro_export]
#[doc(hidden)]
macro_rules! record_globals {
    ($probe:ty) => {
        impl $crate::testing::peer::Globals for $probe {
            fn globals(&self) -> &std::collections::BTreeMap<String, u32> {
                &self.globals
            }
        }

        impl wayland_client::Dispatch<wayland_client::protocol::wl_registry::WlRegistry, ()>
            for $probe
        {
            fn event(
                state: &mut Self,
                _: &wayland_client::protocol::wl_registry::WlRegistry,
                event: wayland_client::protocol::wl_registry::Event,
                _: &(),
                _: &wayland_client::Connection,
                _: &wayland_client::QueueHandle<Self>,
            ) {
                if let wayland_client::protocol::wl_registry::Event::Global {
                    name,
                    interface,
                    ..
                } = event
                {
                    state.globals.insert(interface, name);
                }
            }
        }
    };
}
pub use crate::record_globals;

pub struct Peer<P: 'static> {
    connection: Connection,
    registry: WlRegistry,
    pub queue: EventQueue<P>,
    pub probe: P,
}

impl<P: Default + Dispatch<WlRegistry, ()> + 'static> Peer<P> {
    pub fn new(stream: UnixStream) -> Self {
        stream.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(stream).unwrap();
        let queue = connection.new_event_queue();
        let registry = connection.display().get_registry(&queue.handle(), ());
        Self {
            connection,
            registry,
            queue,
            probe: P::default(),
        }
    }

    /// Flushes requests, reads and dispatches every available event, flushes the replies.
    pub fn dispatch(&mut self) {
        self.try_dispatch()
            .unwrap_or_else(|error| panic!("test client dispatch failed: {error}"));
    }

    pub fn try_dispatch(&mut self) -> Result<(), String> {
        self.connection.flush().map_err(|e| e.to_string())?;
        crate::testing::wayland::dispatch_available(&mut self.queue, &mut self.probe)
            .map_err(|e| e.to_string())?;
        self.connection.flush().map_err(|e| e.to_string())
    }

    /// Shuts the transport down even while a duplicate descriptor keeps it open.
    pub fn disconnect(self) {
        let fd = self.connection.as_fd().try_clone_to_owned().unwrap();
        UnixStream::from(fd).shutdown(Shutdown::Both).unwrap();
    }
}

impl<P: Globals + 'static> Peer<P> {
    pub fn bind<I: Proxy + 'static>(&self, version: u32) -> I
    where
        P: Dispatch<I, ()>,
    {
        self.registry.bind(
            self.probe.globals()[I::interface().name],
            version,
            &self.queue.handle(),
            (),
        )
    }

    /// Binds `wl_seat` at version 5 and every other global at version 1.
    pub fn bind_default<I: Proxy + 'static>(&self) -> I
    where
        P: Dispatch<I, ()>,
    {
        self.bind(if I::interface().name == "wl_seat" {
            5
        } else {
            1
        })
    }
}

/// Connects a new client to the compositor `display` and returns the client's end.
pub fn connect(
    display: &wayland_server::Display<crate::State>,
    policy: &crate::capture::policy::Policy,
) -> UnixStream {
    let (server, client) = UnixStream::pair().unwrap();
    let origin = crate::capture::policy::Origin::new(&server, policy);
    display
        .handle()
        .insert_client(server, std::sync::Arc::new(origin))
        .unwrap();
    client
}

/// One round: every peer dispatches, `serve` runs the compositor side, every peer dispatches
/// the replies.
pub fn pump<P: Default + Dispatch<WlRegistry, ()> + 'static>(
    peers: &mut [Option<Peer<P>>],
    serve: impl FnOnce(),
) {
    for peer in peers.iter_mut().flatten() {
        peer.dispatch();
    }
    serve();
    for peer in peers.iter_mut().flatten() {
        peer.dispatch();
    }
}
