//! Two ordinary Wayland clients with native toplevels and foreign-handle events.
use wayland_client::Proxy;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::foreign::zv2::client::{zxdg_exported_v2, zxdg_imported_v2};
use wayland_protocols::xdg::shell::client::xdg_surface;
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_server::{Display, Resource};
use wm::testing::PassHarness;
use wm::testing::internals::handlers::cleanup::LifecycleCleanupState as _;
use wm::testing::internals::handlers::pass::PassState as _;
use wm_state::State;
use wm_window_ops::arrange::ArrangeState as _;

pub(crate) mod protocol;
use protocol::Peer;

pub(super) struct Window {
    pub surface: WlSurface,
    pub top: XdgToplevel,
    pub id: u32,
    xdg: xdg_surface::XdgSurface,
}

impl Window {
    pub fn destroy(&self) {
        self.top.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

pub(super) struct Pair {
    pub state: State,
    display: Display<State>,
    peers: [Option<Peer>; 2],
}

impl Pair {
    pub fn new() -> Self {
        let (harness, first) = PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let second = wm::testing::peer::connect(&display, &state.consent.policy);
        let mut pair = Self {
            state,
            display,
            peers: [first, second].map(|stream| Some(Peer::new(stream))),
        };
        pair.pump();
        pair.pump();
        pair
    }

    pub fn pump(&mut self) {
        wm::testing::peer::pump(&mut self.peers, || {
            self.display.dispatch_clients(&mut self.state).unwrap();
            self.state.cleanup();
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    pub fn window(&mut self, peer: usize) -> Window {
        let client = self.peers[peer].as_ref().unwrap();
        let queue = client.queue.handle();
        let surface = client
            .probe
            .compositor
            .as_ref()
            .unwrap()
            .create_surface(&queue, ());
        let xdg = client
            .probe
            .shell
            .as_ref()
            .unwrap()
            .get_xdg_surface(&surface, &queue, ());
        let top = xdg.get_toplevel(&queue, ());
        surface.commit();
        self.pump();
        let id = self.state.surfaces.last().unwrap().id;
        self.map(id);
        Window {
            surface,
            top,
            id,
            xdg,
        }
    }

    fn map(&mut self, id: u32) {
        // As in PassHarness::map_toplevels, parenting tests do not need an SHM buffer.
        self.state
            .surfaces
            .iter_mut()
            .find(|surface| surface.id == id)
            .unwrap()
            .mapped = true;
        self.state.model.insert_with_geometry(id, None, None);
        self.state.arrange();
        self.pump();
    }

    pub fn recreate_role(&mut self, peer: usize, window: &mut Window) {
        window.top.destroy();
        self.pump();
        let queue = self.peers[peer].as_ref().unwrap().queue.handle();
        window.top = window.xdg.get_toplevel(&queue, ());
        window.surface.commit();
        self.pump();
        self.map(window.id);
    }

    pub fn export(
        &mut self,
        peer: usize,
        window: &Window,
    ) -> (zxdg_exported_v2::ZxdgExportedV2, String) {
        let client = self.peers[peer].as_ref().unwrap();
        let object = client.probe.exporter.as_ref().unwrap().export_toplevel(
            &window.surface,
            &client.queue.handle(),
            (),
        );
        self.pump();
        self.peers[peer]
            .as_ref()
            .unwrap()
            .probe
            .handles
            .iter()
            .find(|(export, _)| *export == object)
            .unwrap()
            .clone()
    }

    pub fn import(&mut self, peer: usize, handle: &str) -> zxdg_imported_v2::ZxdgImportedV2 {
        let client = self.peers[peer].as_ref().unwrap();
        let object = client.probe.importer.as_ref().unwrap().import_toplevel(
            handle.to_owned(),
            &client.queue.handle(),
            (),
        );
        self.pump();
        object
    }

    pub fn parent(&self, child: &Window) -> Option<u32> {
        self.state
            .surfaces
            .iter()
            .find(|surface| surface.id == child.id)
            .unwrap()
            .window
            .parent_id
    }

    pub fn destroyed(&self, peer: usize, object: &zxdg_imported_v2::ZxdgImportedV2) -> usize {
        self.peers[peer]
            .as_ref()
            .unwrap()
            .probe
            .destroyed
            .iter()
            .filter(|import| *import == object)
            .count()
    }

    pub fn disconnect(&mut self, peer: usize) {
        if let Some(peer) = self.peers[peer].take() {
            peer.disconnect();
        }
        self.pump();
    }

    pub fn retire_import(&mut self, child: &Window, object: &zxdg_imported_v2::ZxdgImportedV2) {
        let client = self
            .state
            .surfaces
            .iter()
            .find(|surface| surface.id == child.id)
            .unwrap()
            .obj
            .client()
            .unwrap();
        let handle = self.display.handle();
        let object: wayland_protocols::xdg::foreign::zv2::server::zxdg_imported_v2::ZxdgImportedV2 =
            client
                .object_from_protocol_id(&handle, object.id().protocol_id())
                .unwrap();
        handle
            .backend_handle()
            .destroy_object::<State>(&object.id())
            .unwrap();
        self.pump();
    }
}
