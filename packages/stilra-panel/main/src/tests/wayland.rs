//! Small Wayland peer. Supply only the registry, outputs and events a test needs.
use crate::State;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};
use stilra_app::Runtime;
use stilra_wlclient::{Globals, Source};
use wayland_client::{Connection, EventQueue, Proxy, globals::registry_queue_init};

pub(crate) const OUTPUT: u32 = 10;
const REGISTRY: u32 = 2;
fn event(socket: &mut UnixStream, id: u32, opcode: u16, body: &[u32]) {
    let size = (body.len() + 2) * 4;
    let words = [id, (size as u32) << 16 | u32::from(opcode)];
    let bytes: Vec<_> = words
        .iter()
        .chain(body)
        .flat_map(|x| x.to_ne_bytes())
        .collect();
    socket.write_all(&bytes).unwrap();
}

fn global(socket: &mut UnixStream, name: u32, interface: &str, version: u32) {
    let len = interface.len() + 1;
    let mut body = vec![name, len as u32];
    let mut bytes = interface.as_bytes().to_vec();
    bytes.resize(len.next_multiple_of(4), 0);
    body.extend(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_ne_bytes),
    );
    body.push(version);
    event(socket, REGISTRY, 0, &body);
}

pub(crate) struct Panel {
    pub state: State,
    pub globals: Globals,
    pub runtime: Runtime<'static, State>,
    pub connection: Connection,
    queue: EventQueue<State>,
    server: UnixStream,
}
impl Panel {
    pub fn new() -> Self {
        let (client, mut server) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(client).unwrap();
        for (name, interface, version) in [
            (1, "wl_compositor", 4),
            (2, "wl_shm", 1),
            (3, "zwlr_layer_shell_v1", 4),
            (4, "wl_data_device_manager", 3),
            (5, "xdg_wm_base", 3),
            (6, "wm_panel_v1", 1),
            (OUTPUT, "wl_output", 4),
        ] {
            global(&mut server, name, interface, version);
        }

        // registry_queue_init's get_registry and sync allocate objects 2 and 3.
        event(&mut server, 3, 0, &[1]);
        let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
        let globals = Globals::new(globals);
        let mut runtime = Runtime::new(Source::from_queue(
            connection.clone(),
            connection.new_event_queue(),
        ))
        .unwrap();
        let launches = State::watch_dock_launches(&mut runtime).unwrap();
        let mut state = State::new(&globals, &queue.handle(), launches).unwrap();
        state.screens.changed(OUTPUT);
        Self {
            state,
            globals,
            runtime,
            connection,
            queue,
            server,
        }
    }
    pub fn send(&mut self, object: u32, opcode: u16, data: &[u32]) {
        event(&mut self.server, object, opcode, data);
    }
    pub fn dispatch(&mut self) {
        self.connection.prepare_read().unwrap().read().unwrap();
        assert!(self.queue.dispatch_pending(&mut self.state).unwrap() > 0);
    }
    pub fn seat(&mut self, name: u32) {
        global(&mut self.server, name, "wl_seat", 5);
        self.dispatch();
    }
    pub fn remove(&mut self, name: u32) {
        self.send(REGISTRY, 1, &[name]);
        self.dispatch();
    }
    pub fn output(&mut self, transform: u32) {
        let id = self
            .state
            .screens
            .outputs()
            .get(OUTPUT)
            .unwrap()
            .wl_output()
            .id()
            .protocol_id();
        self.send(id, 0, &[0, 0, 500, 300, 0, 1, 0, 1, 0, transform]);
        self.send(id, 1, &[1, 1920, 1080, 60000]);
        self.send(id, 2, &[]);
        self.dispatch();
    }
    pub fn requests(&mut self, object: u32) -> Vec<(u16, Vec<u32>)> {
        self.connection.flush().unwrap();
        self.server.set_nonblocking(true).unwrap();
        let mut bytes = Vec::new();
        assert_eq!(
            self.server.read_to_end(&mut bytes).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        self.server.set_nonblocking(false).unwrap();
        let mut data = bytes.as_slice();
        let mut result = Vec::new();
        while !data.is_empty() {
            let id = u32::from_ne_bytes(data[..4].try_into().unwrap());
            let header = u32::from_ne_bytes(data[4..8].try_into().unwrap());
            if id == object {
                result.push((
                    header as u16,
                    data[8..(header >> 16) as usize]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .copied()
                        .map(u32::from_ne_bytes)
                        .collect(),
                ));
            }

            data = &data[(header >> 16) as usize..];
        }
        result
    }
}
