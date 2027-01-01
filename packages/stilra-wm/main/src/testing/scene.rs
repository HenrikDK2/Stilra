//! A compositor `State` with test clients on socket pairs, for tests that need real
//! `wl_buffer` and `wl_surface` resources, and the `wl_buffer.release` events clients receive.
use crate::user_data::Data;
use crate::window_management::lifecycle::LifecycleState as _;
#[cfg(feature = "unit-tests")]
use std::io::Read;
use std::os::unix::net::UnixStream;
#[cfg(feature = "unit-tests")]
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::protocol::wl_surface::WlSurface;
use wayland_server::{Client, Display};
use wm_buffer::SolidPixel;

pub(crate) struct Scene {
    pub(crate) display: Display<crate::state::State>,
    pub(crate) state: crate::state::State,
    pub(crate) clients: Vec<(Client, UnixStream)>,
}

impl Scene {
    pub(crate) fn new(clients: usize) -> Self {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let clients = (0..clients)
            .map(|_| {
                let (server, stream) = UnixStream::pair().unwrap();
                stream.set_nonblocking(true).unwrap();
                let origin = crate::capture::policy::Origin::new(&server, &state.consent.policy);
                let client = display
                    .handle()
                    .insert_client(server, std::sync::Arc::new(origin))
                    .unwrap();
                (client, stream)
            })
            .collect();

        Self {
            display,
            state,
            clients,
        }
    }

    /// A buffer with the next server-allocated id of `client`; the first one of two clients
    /// shares its protocol id.
    pub(crate) fn test_buffer(&self, client: usize) -> WlBuffer {
        self.clients[client]
            .0
            .create_resource::<WlBuffer, SolidPixel, crate::state::State>(
                &self.display.handle(),
                1,
                SolidPixel([0; 4]),
            )
            .unwrap()
    }

    pub(crate) fn surface(&mut self, client: usize, id: u32) -> usize {
        let surface = self.clients[client]
            .0
            .create_resource::<WlSurface, Data<()>, crate::state::State>(
                &self.display.handle(),
                id,
                Data(()),
            )
            .unwrap();
        self.state.new_surface(surface);

        self.state.surfaces.len() - 1
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn destroy(&self, buffer: &WlBuffer) {
        self.display
            .handle()
            .backend_handle()
            .destroy_object::<crate::state::State>(&buffer.id())
            .unwrap();
    }

    /// The protocol ids of the `wl_buffer.release` events each client has received.
    #[cfg(feature = "unit-tests")]
    pub(crate) fn released(&mut self) -> Vec<(usize, u32)> {
        self.display.flush_clients().unwrap();
        let mut out = Vec::new();

        for (index, (_, stream)) in self.clients.iter_mut().enumerate() {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);

            let mut rest = &bytes[..];

            while rest.len() >= 8 {
                let object = u32::from_ne_bytes(rest[..4].try_into().unwrap());
                let word = u32::from_ne_bytes(rest[4..8].try_into().unwrap());
                // Only a release is 8 bytes with opcode 0; other events (delete_id, ...) are skipped.
                if object != 1 && (word >> 16, word & 0xffff) == (8, 0) {
                    out.push((index, object));
                }
                rest = &rest[(word >> 16) as usize..];
            }
        }

        out
    }
}
