//! Two clients around the ordinary dispatch/cleanup/pass boundary, without a renderer.
use std::os::fd::AsFd;
use std::time::Duration;
use stilra_sys::event::wait_readable;
use stilra_sys::time::monotonic_ns;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::ExtIdleNotificationV1;
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1;
use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_manager_v1::ZwlrOutputPowerManagerV1;
use wayland_protocols_wlr::output_power_management::v1::client::zwlr_output_power_v1::{
    Mode, ZwlrOutputPowerV1,
};
use wayland_server::Display;
use wm::testing::PassHarness;
use wm::testing::internals::handlers::cleanup::LifecycleCleanupState as _;
use wm::testing::internals::handlers::pass::PassState as _;
use wm_core::config::Idle as IdleConfig;
use wm_core::layout::Rect;
use wm_idle::evaluate::IdleEvaluateState as _;
use wm_state::State;

pub(crate) mod protocol;
pub(super) use protocol::Event;
use protocol::Peer;

pub(super) struct Watch {
    pub object: ExtIdleNotificationV1,
    pub before: u64,
    pub after: u64,
    peer: usize,
    token: u32,
}

pub(super) struct Surface {
    object: WlSurface,
    id: u32,
}

pub(super) struct Pair {
    pub state: State,
    display: Display<State>,
    peers: [Option<Peer>; 2],
    next_watch: u32,
}

impl Pair {
    pub fn new() -> Self {
        let (harness, first) = PassHarness::new(false);
        let (display, mut state) = harness.into_parts();
        state.idle_configure(IdleConfig {
            dim: None,
            lock: None,
            screen_off: None,
            suspend: None,
            ..IdleConfig::default()
        });
        let second = wm::testing::peer::connect(&display, &state.consent.policy);
        let mut pair = Self {
            state,
            display,
            peers: [first, second].map(|stream| Some(Peer::new(stream))),
            next_watch: 0,
        };
        pair.pump();
        pair
    }

    pub fn pump(&mut self) {
        wm::testing::peer::pump(&mut self.peers, || {
            self.display.dispatch_clients(&mut self.state).unwrap();
            self.state.cleanup();
            self.state.before_draw(&self.display.handle());
            self.state.flush_client_events(&mut self.display).unwrap();
        });
    }

    fn flush(&mut self) {
        self.state.flush_client_events(&mut self.display).unwrap();
        for peer in self.peers.iter_mut().flatten() {
            peer.dispatch();
        }
    }

    pub fn watch(&mut self, peer: usize, timeout: u32, input_only: bool) -> Watch {
        self.next_watch += 1;
        let token = self.next_watch;
        let client = self.peers[peer].as_ref().unwrap();
        let queue = client.queue.handle();
        let manager = client.bind::<ExtIdleNotifierV1>(2);
        let seat = client.bind::<WlSeat>(1);
        let before = monotonic_ns();
        let object = if input_only {
            manager.get_input_idle_notification(timeout, &seat, &queue, token)
        } else {
            manager.get_idle_notification(timeout, &seat, &queue, token)
        };
        self.pump();
        Watch {
            object,
            before,
            after: monotonic_ns(),
            peer,
            token,
        }
    }

    pub fn watch_expect_error(&mut self, peer: usize, timeout: u32) -> bool {
        self.next_watch += 1;
        let token = self.next_watch;
        let client = self.peers[peer].as_ref().unwrap();
        let queue = client.queue.handle();
        let manager = client.bind::<ExtIdleNotifierV1>(2);
        let seat = client.bind::<WlSeat>(1);
        let _object = manager.get_idle_notification(timeout, &seat, &queue, token);
        client.queue.flush().unwrap();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.state.cleanup();
        self.state.flush_client_events(&mut self.display).unwrap();
        self.peers[peer].as_mut().unwrap().try_dispatch().is_err()
    }

    pub fn events(&self, watch: &Watch) -> Vec<Event> {
        self.peers[watch.peer]
            .as_ref()
            .unwrap()
            .probe
            .events
            .iter()
            .filter_map(|(token, event)| (*token == watch.token).then_some(*event))
            .collect()
    }

    pub fn evaluate(&mut self, now: u64) {
        self.state.idle_evaluate(now);
        self.flush();
    }

    pub fn input(&mut self) {
        self.state.note_input();
        self.state.before_draw(&self.display.handle());
        self.flush();
    }

    pub fn expire(&mut self) {
        assert!(
            wait_readable(
                self.state.session.idle.timer.as_fd(),
                Duration::from_secs(1)
            )
            .unwrap()
        );
        self.state.idle_timer_fired().unwrap();
        self.flush();
    }

    pub fn surface(&mut self, peer: usize, visible: bool) -> Surface {
        let client = self.peers[peer].as_ref().unwrap();
        let object = client
            .bind::<WlCompositor>(1)
            .create_surface(&client.queue.handle(), ());
        self.pump();
        let id = self.state.surfaces.last().unwrap().id;
        let surface = Surface { object, id };
        self.visible(&surface, visible);
        surface
    }

    pub fn visible(&mut self, surface: &Surface, visible: bool) {
        self.state
            .surfaces
            .iter_mut()
            .find(|candidate| candidate.id == surface.id)
            .unwrap()
            .rect = visible.then_some(Rect::new(0, 0, 100, 100));
        self.pump();
    }

    pub fn inhibit(&mut self, peer: usize, surface: &Surface) -> ZwpIdleInhibitorV1 {
        let inhibitor = self.queue_inhibit(peer, surface);
        self.pump();
        inhibitor
    }

    pub fn queue_inhibit(&self, peer: usize, surface: &Surface) -> ZwpIdleInhibitorV1 {
        let client = self.peers[peer].as_ref().unwrap();
        client.bind::<ZwpIdleInhibitManagerV1>(1).create_inhibitor(
            &surface.object,
            &client.queue.handle(),
            (),
        )
    }

    pub fn power(&mut self, peer: usize) -> ZwlrOutputPowerV1 {
        let client = self.peers[peer].as_ref().unwrap();
        let power = client.bind::<ZwlrOutputPowerManagerV1>(1).get_output_power(
            &client.bind::<WlOutput>(1),
            &client.queue.handle(),
            (),
        );
        self.pump();
        power
    }

    pub fn power_modes(&self, peer: usize) -> &[Mode] {
        &self.peers[peer].as_ref().unwrap().probe.power_modes
    }

    pub fn disconnect(&mut self, peer: usize) {
        self.peers[peer] = None;
        self.pump();
    }
}
