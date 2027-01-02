//! What a client sees when a frame callback and a held motion are due together.
use crate::backend::kms::tests::timing::present;
use stilra_journey::testing::PassHarness;
use stilra_sys::opt::with_opt;
use stilra_sys::time::monotonic_ns;
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{
        wl_callback, wl_compositor::WlCompositor, wl_pointer, wl_registry, wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};
use wm_core::layout::Rect;
use wm_input_ops::pointer::motion::PointerMotionState as _;

const SECOND: u64 = 1_000_000_000;

#[derive(Debug, PartialEq)]
enum Wire {
    Motion(u32),
    Done,
}

#[derive(Default)]
struct Probe {
    compositor: Option<WlCompositor>,
    events: Vec<Wire>,
}

noop_core!(Probe: WlCompositor, WlSeat, WlSurface);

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
                "wl_seat" => {
                    let seat = registry.bind::<WlSeat, _, _>(name, 5, queue, ());
                    seat.get_pointer(queue, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Motion { time, .. } = event {
            state.events.push(Wire::Motion(time));
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.events.push(Wire::Done);
    }
}

/// One client with a window under the pointer, and a second surface that draws.
struct Scene {
    harness: PassHarness,
    client: [Option<stilra_journey::testing::peer::Peer<Probe>>; 1],
    surfaces: Vec<WlSurface>,
}

impl Scene {
    fn new() -> Self {
        let (harness, stream) = PassHarness::new(false);
        let mut scene = Self {
            harness,
            client: [Some(stilra_journey::testing::peer::Peer::new(stream))],
            surfaces: Vec::new(),
        };
        scene.pump();
        scene.pump();
        let client = scene.client[0].as_ref().unwrap();
        let compositor = client.probe.compositor.as_ref().unwrap();
        let surface = compositor.create_surface(&client.queue.handle(), ());
        scene.surfaces.push(surface);
        scene.pump();
        scene.harness.state().surfaces[0].rect = Some(Rect::new(0, 0, 500, 500));
        scene.harness.state().motion(1, 100.0, 100.0);
        scene.request_frame();
        scene.received();
        scene
    }

    fn pump(&mut self) {
        stilra_journey::testing::peer::pump(&mut self.client, || {
            self.harness.dispatch_and_flush();
            self.harness.flush_wayland();
        });
    }

    fn request_frame(&mut self) {
        let queue = self.client[0].as_ref().unwrap().queue.handle();
        self.surfaces[0].frame(&queue, ());
        self.surfaces[0].commit();
        self.pump();
    }

    /// Holds a motion whose predecessor left `ago` nanoseconds before now.
    fn hold(&mut self, time: u32, ago: u64) {
        let state = self.harness.state();
        // Far in the future while the motion arrives, so that it is held whatever the clock does.
        state.pointer.motion.sent_at(monotonic_ns() + SECOND);
        state.motion(time, 101.0, 100.0);
        assert!(state.pointer.motion.held_since().is_some());
        state.pointer.motion.sent_at(monotonic_ns() - ago);
    }

    fn received(&mut self) -> Vec<Wire> {
        self.pump();
        std::mem::take(&mut self.client[0].as_mut().unwrap().probe.events)
    }
}

/// Half of a 120 Hz refresh period, the harness output's rate.
const INTERVAL: u64 = 4_166_666;
const SWITCH: &str = "motion-with-callbacks";

#[stilra_unit::test]
fn a_held_motion_precedes_the_callback_that_wakes_its_client() {
    let mut scene = Scene::new();
    scene.hold(7, INTERVAL * 3 / 4);
    let state = scene.harness.state();
    present(state, 1);

    assert_eq!(scene.received(), [Wire::Motion(7), Wire::Done]);
    assert!(scene.harness.state().pointer.motion.held_since().is_none());
}

#[stilra_unit::test]
fn the_early_motion_does_not_bring_the_next_one_forward() {
    let mut scene = Scene::new();
    scene.hold(7, INTERVAL * 3 / 4);
    let due = scene.harness.state().pointer.motion.held_since().unwrap().1 + INTERVAL;
    let state = scene.harness.state();
    present(state, 1);

    assert!(state.pointer.motion.last_sent() >= due - 1);
}

#[stilra_unit::test]
fn motion_stays_held_without_a_callback_or_too_soon() {
    let mut scene = Scene::new();
    // Just sent: a client that draws faster than the refresh must not get more events.
    scene.hold(7, 0);
    scene
        .harness
        .state()
        .pointer
        .motion
        .sent_at(monotonic_ns() + SECOND);
    let state = scene.harness.state();
    present(state, 1);
    assert_eq!(scene.received(), [Wire::Done]);

    // No callback asked for: nothing wakes the client.
    scene.hold(8, INTERVAL * 3 / 4);
    let state = scene.harness.state();
    present(state, 2);
    assert!(state.pointer.motion.held_since().is_some());
}

#[stilra_unit::test]
fn the_switch_keeps_the_timer_path() {
    let mut scene = Scene::new();
    with_opt(SWITCH, false, || {
        scene.hold(7, INTERVAL * 3 / 4);
        let state = scene.harness.state();
        present(state, 1);
        assert!(state.pointer.motion.held_since().is_some());
    });
}
