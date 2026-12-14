//! Actual feedback table events around an injected copier-device selection.
use super::*;
use std::{
    fs::File,
    os::unix::{fs::FileExt, net::UnixStream},
};
use wayland_client::{
    Connection, EventQueue, QueueHandle, backend::WaylandError, protocol::wl_registry,
};
use wayland_protocols::wp::linux_dmabuf::zv1::{
    client::{
        zwp_linux_dmabuf_feedback_v1 as client_feedback, zwp_linux_dmabuf_v1 as client_manager,
    },
    server::zwp_linux_dmabuf_v1 as manager,
};
use wayland_server::{Client, DataInit, Display, DisplayHandle, New};

#[derive(Default)]
struct Server {
    copier: Copier<u8>,
}

impl wayland_server::GlobalDispatch<manager::ZwpLinuxDmabufV1, Shared> for Server {
    fn bind(
        state: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<manager::ZwpLinuxDmabufV1>,
        data: &Shared,
        init: &mut DataInit<'_, Self>,
    ) {
        state.copier.linear = Some(data.clone());
        init.init(new, data.clone());
    }
}

impl wayland_server::Dispatch<manager::ZwpLinuxDmabufV1, Shared> for Server {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &manager::ZwpLinuxDmabufV1,
        req: manager::Request,
        data: &Shared,
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::GetDefaultFeedback { id } = req {
            let obj = init.init(id, ());
            state.copier.initial_feedback(obj.clone(), data);
            state.copier.listeners.push(obj);
        }
    }
}

impl wayland_server::Dispatch<feedback::ZwpLinuxDmabufFeedbackV1, ()> for Server {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &feedback::ZwpLinuxDmabufFeedbackV1,
        _: feedback::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

#[derive(Default)]
struct Probe {
    manager: Option<client_manager::ZwpLinuxDmabufV1>,
    table: Vec<(u32, u64)>,
    packets: Vec<(usize, Vec<(u32, u64)>)>,
}

impl wayland_client::Dispatch<wl_registry::WlRegistry, ()> for Probe {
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
            && interface == "zwp_linux_dmabuf_v1"
        {
            state.manager = Some(registry.bind(name, 4, queue, ()));
        }
    }
}

wayland_client::delegate_noop!(Probe: ignore client_manager::ZwpLinuxDmabufV1);

impl wayland_client::Dispatch<client_feedback::ZwpLinuxDmabufFeedbackV1, usize> for Probe {
    fn event(
        state: &mut Self,
        _: &client_feedback::ZwpLinuxDmabufFeedbackV1,
        event: client_feedback::Event,
        id: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            client_feedback::Event::FormatTable { fd, size } => {
                let mut bytes = vec![0; size as usize];
                File::from(fd).read_exact_at(&mut bytes, 0).unwrap();
                let (entries, rest) = bytes.as_chunks::<16>();
                assert!(rest.is_empty());
                state.table = entries
                    .iter()
                    .map(|entry| {
                        (
                            u32::from_ne_bytes(entry[..4].try_into().unwrap()),
                            u64::from_ne_bytes(entry[8..].try_into().unwrap()),
                        )
                    })
                    .collect();
            }
            client_feedback::Event::TrancheFormats { indices } => {
                assert_eq!(
                    indices,
                    (0..state.table.len() as u16)
                        .flat_map(u16::to_ne_bytes)
                        .collect::<Vec<_>>()
                );
            }
            client_feedback::Event::Done => state.packets.push((*id, state.table.clone())),
            _ => {}
        }
    }
}

pub(super) struct Wire {
    display: Display<Server>,
    server: Server,
    connection: Connection,
    queue: EventQueue<Probe>,
    probe: Probe,
}

impl Wire {
    pub(super) fn new() -> Self {
        let display = Display::new().unwrap();
        let (server, client) = UnixStream::pair().unwrap();
        client.set_nonblocking(true).unwrap();
        display
            .handle()
            .insert_client(server, Arc::new(()))
            .unwrap();
        display
            .handle()
            .create_global::<Server, manager::ZwpLinuxDmabufV1, _>(
                4,
                Arc::new(Feedback::with_formats(FORMATS.to_vec()).unwrap()),
            );
        let connection = Connection::from_socket(client).unwrap();
        let queue = connection.new_event_queue();
        connection.display().get_registry(&queue.handle(), ());
        let mut wire = Self {
            display,
            server: Server::default(),
            connection,
            queue,
            probe: Probe::default(),
        };
        wire.pump();
        wire.pump();
        wire
    }

    pub(super) fn copier(&mut self) -> &mut Copier<u8> {
        &mut self.server.copier
    }

    pub(super) fn request(&mut self, id: usize) {
        self.probe
            .manager
            .as_ref()
            .unwrap()
            .get_default_feedback(&self.queue.handle(), id);
        self.pump();
    }

    pub(super) fn pump(&mut self) {
        self.connection.flush().unwrap();
        self.display.dispatch_clients(&mut self.server).unwrap();
        self.display.flush_clients().unwrap();
        if let Some(read) = self.queue.prepare_read() {
            match read.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => panic!("read feedback: {error}"),
            }
        }
        self.queue.dispatch_pending(&mut self.probe).unwrap();
    }

    pub(super) fn last(&self, id: usize) -> &[(u32, u64)] {
        &self
            .probe
            .packets
            .iter()
            .rev()
            .find(|packet| packet.0 == id)
            .unwrap()
            .1
    }

    pub(super) fn packet_count(&self) -> usize {
        self.probe.packets.len()
    }
}
