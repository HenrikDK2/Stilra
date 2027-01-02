//! Virtual wheel requests reach receivers as complete versioned pointer frames.
use super::*;
use wayland_client::{
    WEnum,
    protocol::{
        wl_compositor::WlCompositor,
        wl_pointer::{self, Axis, WlPointer},
    },
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1 as PointerManager,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1 as Pointer,
};
use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm::testing::internals::user_data::Data;

#[derive(Debug, PartialEq)]
pub(super) enum Recorded {
    Enter,
    Discrete(Axis, i32),
    Value120(Axis, i32),
    Axis(u32, Axis, f64),
    Frame,
}

impl Dispatch<WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event::*;
        let recorded = match event {
            Enter { .. } => Recorded::Enter,
            AxisDiscrete {
                axis: WEnum::Value(axis),
                discrete,
            } => Recorded::Discrete(axis, discrete),
            AxisValue120 {
                axis: WEnum::Value(axis),
                value120,
            } => Recorded::Value120(axis, value120),
            Axis {
                time,
                axis: WEnum::Value(axis),
                value,
            } => Recorded::Axis(time, axis, value),
            Frame => Recorded::Frame,
            _ => return,
        };
        state.pointer_events.push(recorded);
    }
}

fn receiver(version: u32) -> (TestSeat, Pointer) {
    let mut seat = TestSeat::new("virtual-input");
    if version >= 8 {
        // Production advertises version 5; exercise the existing value120 branch too.
        seat.display
            .handle()
            .create_global::<State, wayland_server::protocol::wl_seat::WlSeat, _>(
                version,
                Data(()),
            );
        seat.pump();
    }
    let q = &seat.queue.handle();
    let name = seat.probe.globals[WlSeat::interface().name];
    let native: WlSeat = seat.registry.bind(name, version, q, ());
    let _pointer = native.get_pointer(q, ());
    let _surface = seat.bind::<WlCompositor>().create_surface(q, ());
    let source = seat
        .bind::<PointerManager>()
        .create_virtual_pointer(None, q, ());
    seat.pump();
    seat.state.surfaces[0].rect = Some(seat.state.bounds());
    seat.state.motion(0, 20., 20.);
    seat.pump();
    assert!(seat.probe.pointer_events.contains(&Recorded::Enter));
    seat.probe.pointer_events.clear();
    (seat, source)
}

#[stilra_unit::test]
fn discrete_scroll_pairs_axis_for_every_pointer_version() {
    let axis = Axis::VerticalScroll;
    for version in [1, 5, 8] {
        let (mut seat, source) = receiver(version);
        source.axis_discrete(73, axis, -20., -2);
        source.frame();
        seat.pump();
        let mut expected = match version {
            1 => vec![],
            5 => vec![Recorded::Discrete(axis, -2)],
            _ => vec![Recorded::Value120(axis, -240)],
        };
        expected.push(Recorded::Axis(73, axis, -20.));
        if version >= 5 {
            expected.push(Recorded::Frame);
        }
        assert_eq!(
            seat.probe.pointer_events, expected,
            "pointer version {version}"
        );
    }
}

#[stilra_unit::test]
fn zero_discrete_scroll_keeps_axis_without_zero_steps() {
    let axis = Axis::HorizontalScroll;
    for version in [5, 8] {
        let (mut seat, source) = receiver(version);
        source.axis_discrete(91, axis, 1.5, 0);
        source.frame();
        seat.pump();
        assert_eq!(
            seat.probe.pointer_events,
            [Recorded::Axis(91, axis, 1.5), Recorded::Frame],
            "pointer version {version}"
        );
    }
}

#[stilra_unit::test]
fn large_discrete_scroll_preserves_direction_and_axis() {
    let axis = Axis::VerticalScroll;
    for (steps, value) in [(i32::MIN, -25.), (i32::MAX, 25.)] {
        let (mut seat, source) = receiver(8);
        source.axis_discrete(100, axis, value, steps);
        source.frame();
        seat.pump();
        assert_eq!(
            seat.probe.pointer_events,
            [
                Recorded::Value120(axis, steps),
                Recorded::Axis(100, axis, value),
                Recorded::Frame,
            ]
        );
    }
}
