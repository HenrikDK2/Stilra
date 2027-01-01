//! Clients on socket pairs, for real `wl_buffer` ids and client ids.
use std::os::unix::net::UnixStream;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, Resource};

pub(super) struct Scene {
    display: Display<World>,
    clients: Vec<(Client, UnixStream)>,
}

struct World;

impl Dispatch<WlBuffer, ()> for World {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WlBuffer,
        _: <WlBuffer as Resource>::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Scene {
    pub(super) fn new(clients: usize) -> Self {
        let display = Display::new().unwrap();
        let clients = (0..clients)
            .map(|_| {
                let (server, stream) = UnixStream::pair().unwrap();
                let client = display
                    .handle()
                    .insert_client(server, std::sync::Arc::new(()))
                    .unwrap();
                (client, stream)
            })
            .collect();

        Self { display, clients }
    }

    /// A buffer with the next server-allocated id of `client`.
    pub(super) fn test_buffer(&self, client: usize) -> WlBuffer {
        self.clients[client]
            .0
            .create_resource::<WlBuffer, (), World>(&self.display.handle(), 1, ())
            .unwrap()
    }
}
