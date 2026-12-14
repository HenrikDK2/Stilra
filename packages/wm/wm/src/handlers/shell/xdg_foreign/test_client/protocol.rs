//! Client event decoding and nonblocking dispatch for the parenting fixture.
use std::{
    net::Shutdown,
    os::{fd::AsFd, unix::net::UnixStream},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    backend::WaylandError,
    delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_registry, wl_surface::WlSurface},
};
use wayland_protocols::xdg::{
    foreign::zv2::client::{
        zxdg_exported_v2, zxdg_exporter_v2, zxdg_imported_v2, zxdg_importer_v2,
    },
    shell::client::{xdg_surface, xdg_toplevel::XdgToplevel, xdg_wm_base},
};

#[derive(Default)]
pub(super) struct Probe {
    pub compositor: Option<WlCompositor>,
    pub shell: Option<xdg_wm_base::XdgWmBase>,
    pub exporter: Option<zxdg_exporter_v2::ZxdgExporterV2>,
    pub importer: Option<zxdg_importer_v2::ZxdgImporterV2>,
    pub handles: Vec<(zxdg_exported_v2::ZxdgExportedV2, String)>,
    pub destroyed: Vec<zxdg_imported_v2::ZxdgImportedV2>,
}

delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);
delegate_noop!(Probe: ignore XdgToplevel);
delegate_noop!(Probe: ignore zxdg_exporter_v2::ZxdgExporterV2);
delegate_noop!(Probe: ignore zxdg_importer_v2::ZxdgImporterV2);

impl Dispatch<wl_registry::WlRegistry, ()> for Probe {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => state.compositor = Some(registry.bind(name, 1, queue, ())),
                "xdg_wm_base" => state.shell = Some(registry.bind(name, 1, queue, ())),
                "zxdg_exporter_v2" => state.exporter = Some(registry.bind(name, 1, queue, ())),
                "zxdg_importer_v2" => state.importer = Some(registry.bind(name, 1, queue, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Probe {
    fn event(
        _: &mut Self,
        object: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            object.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Probe {
    fn event(
        _: &mut Self,
        object: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            object.ack_configure(serial);
        }
    }
}

impl Dispatch<zxdg_exported_v2::ZxdgExportedV2, ()> for Probe {
    fn event(
        state: &mut Self,
        object: &zxdg_exported_v2::ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            state.handles.push((object.clone(), handle));
        }
    }
}

impl Dispatch<zxdg_imported_v2::ZxdgImportedV2, ()> for Probe {
    fn event(
        state: &mut Self,
        object: &zxdg_imported_v2::ZxdgImportedV2,
        event: zxdg_imported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_imported_v2::Event::Destroyed = event {
            state.destroyed.push(object.clone());
        }
    }
}

pub(super) struct Peer {
    connection: Connection,
    pub queue: EventQueue<Probe>,
    pub probe: Probe,
}

impl Peer {
    pub fn new(stream: UnixStream) -> Self {
        stream.set_nonblocking(true).unwrap();
        let connection = Connection::from_socket(stream).unwrap();
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        Self {
            connection,
            queue,
            probe: Probe::default(),
        }
    }

    pub fn disconnect(self) {
        let fd = self.connection.as_fd().try_clone_to_owned().unwrap();
        UnixStream::from(fd).shutdown(Shutdown::Both).unwrap();
    }

    pub fn dispatch(&mut self) {
        self.connection.flush().unwrap();
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("foreign client dispatch failed: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
        self.connection.flush().unwrap();
    }
}

#[test]
fn disconnect_closes_transport_with_a_duplicate_descriptor() {
    use std::io::Read;

    let (mut server, client) = UnixStream::pair().unwrap();
    server.set_nonblocking(true).unwrap();
    let duplicate = client.try_clone().unwrap();
    let peer = Peer::new(client);
    peer.disconnect();
    // Buffered protocol traffic is allowed, but shutdown must make EOF immediate.
    server.read_to_end(&mut Vec::new()).unwrap();
    drop(duplicate);
}
