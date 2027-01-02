//! Real protocol requests around a pointer drag, without a renderer or SHM buffers.
use wayland_client::Proxy;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::WlDataOffer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_server::Display;
use wayland_server::protocol::wl_pointer::ButtonState;
use wm::testing::PassHarness;
use wm::testing::internals::handlers::cleanup::LifecycleCleanupState as _;
use wm::testing::internals::handlers::pass::PassState as _;
use wm::testing::internals::input::ownership::OwnershipStateApi as _;
use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm_core::layout::Rect;
use wm_state::State;

pub(crate) mod protocol;
use protocol::Peer;
pub(super) use protocol::SourceEvent;

const LEFT: u32 = 0x110;
const MIME: &str = "text/plain";

pub(super) struct Pair {
    pub state: State,
    display: Display<State>,
    peers: [Option<Peer>; 2],
}

impl Pair {
    pub fn new(source_version: u32, target_version: u32) -> Self {
        let (harness, first) = PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let second = wm::testing::peer::connect(&display, &state.consent.policy);
        let mut pair = Self {
            state,
            display,
            peers: [first, second].map(|stream| Some(Peer::new(stream))),
        };
        pair.pump();
        for (index, version) in [source_version, target_version].into_iter().enumerate() {
            let peer = pair.peers[index].as_mut().unwrap();
            let queue = peer.queue.handle();
            let surface = peer.bind::<WlCompositor>(1).create_surface(&queue, ());
            let seat = peer.bind::<WlSeat>(5);
            seat.get_pointer(&queue, ());
            let manager = peer.bind::<WlDataDeviceManager>(version);
            peer.probe.device = Some(manager.get_data_device(&seat, &queue, ()));
            peer.probe.surface = Some(surface);
            if index == 0 {
                let source = manager.create_data_source(&queue, ());
                source.offer(MIME.to_owned());
                peer.probe.source = Some(source);
            }
            pair.pump();
            pair.state.surfaces.last_mut().unwrap().rect =
                Some(Rect::new(index as i32 * 600, 0, 400, 400));
        }
        pair
    }

    pub fn pump(&mut self) {
        wm::testing::peer::pump(&mut self.peers, || {
            self.display.dispatch_clients(&mut self.state).unwrap();
            self.state.cleanup();
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    pub fn start(&mut self, actions: DndAction) -> WlDataOffer {
        let source = self.peers[0]
            .as_ref()
            .unwrap()
            .probe
            .source
            .as_ref()
            .unwrap();
        if source.version() >= 3 {
            source.set_actions(actions);
        }
        self.state.motion(1, 100.0, 100.0);
        self.pump();
        self.button(true);
        let peer = self.peers[0].as_ref().unwrap();
        peer.probe.device.as_ref().unwrap().start_drag(
            peer.probe.source.as_ref(),
            peer.probe.surface.as_ref().unwrap(),
            None,
            peer.probe.press_serial,
        );
        self.pump();
        assert!(self.state.selection.drag_drop.is_some());
        self.state.motion(2, 700.0, 100.0);
        self.pump();
        self.peers[1]
            .as_ref()
            .unwrap()
            .probe
            .offer
            .clone()
            .expect("target offer")
    }

    pub fn accept(&mut self, offer: &WlDataOffer, action: DndAction) {
        let serial = self.peers[1].as_ref().unwrap().probe.enter_serial;
        offer.accept(serial, Some(MIME.to_owned()));
        if offer.version() >= 3 {
            offer.set_actions(action, action);
        }
        self.pump();
    }

    fn button(&mut self, down: bool) {
        self.state.pointer_button(
            3,
            LEFT,
            if down {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
        );
        self.pump();
    }

    pub fn release(&mut self) {
        self.button(false);
        assert!(
            self.state.selection.drag_drop.is_none(),
            "completion outlives the input grab"
        );
    }

    pub fn leave_target(&mut self) {
        self.state.motion(4, 1500.0, 900.0);
        self.pump();
    }

    pub fn disconnect_target(&mut self) {
        self.peers[1] = None;
        self.pump();
    }

    pub fn events(&self) -> &[SourceEvent] {
        &self.peers[0].as_ref().unwrap().probe.events
    }

    pub fn drops(&self) -> usize {
        self.peers[1].as_ref().unwrap().probe.drops
    }
}
