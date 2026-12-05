use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::wp::tablet::zv2::client::{
    zwp_tablet_manager_v2 as manager, zwp_tablet_pad_group_v2 as group,
    zwp_tablet_pad_ring_v2 as ring, zwp_tablet_pad_strip_v2 as strip, zwp_tablet_pad_v2 as pad,
    zwp_tablet_seat_v2 as seat, zwp_tablet_tool_v2 as tool, zwp_tablet_v2 as device,
};

pub(super) fn bind(
    globals: &GlobalList,
    handle: &QueueHandle<Logger>,
    wl_seat: &wl_seat::WlSeat,
) -> Result<(), wayland_client::globals::BindError> {
    let manager = globals.bind::<manager::ZwpTabletManagerV2, _, _>(handle, 1..=1, ())?;
    manager.get_tablet_seat(wl_seat, handle, ());

    Ok(())
}

delegate_noop!(Logger: ignore manager::ZwpTabletManagerV2);
delegate_noop!(Logger: ignore device::ZwpTabletV2);
impl Dispatch<group::ZwpTabletPadGroupV2, ()> for Logger {
    wayland_client::event_created_child!(Logger, group::ZwpTabletPadGroupV2, [
        1 => (ring::ZwpTabletPadRingV2, ()),
        2 => (strip::ZwpTabletPadStripV2, ()),
    ]);

    fn event(
        _: &mut Self,
        _: &group::ZwpTabletPadGroupV2,
        _: group::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ring::ZwpTabletPadRingV2, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &ring::ZwpTabletPadRingV2,
        event: ring::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ring::Event::Angle { degrees } => eprintln!("ring angle {degrees:.0}"),
            ring::Event::Stop => eprintln!("ring stop"),
            ring::Event::Frame { .. } => eprintln!("ring frame"),
            _ => {}
        }
    }
}

impl Dispatch<strip::ZwpTabletPadStripV2, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &strip::ZwpTabletPadStripV2,
        event: strip::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            strip::Event::Position { position } => eprintln!("strip position {position}"),
            strip::Event::Stop => eprintln!("strip stop"),
            strip::Event::Frame { .. } => eprintln!("strip frame"),
            _ => {}
        }
    }
}

impl Dispatch<seat::ZwpTabletSeatV2, ()> for Logger {
    wayland_client::event_created_child!(Logger, seat::ZwpTabletSeatV2, [
        0 => (device::ZwpTabletV2, ()),
        1 => (tool::ZwpTabletToolV2, ()),
        2 => (pad::ZwpTabletPadV2, ()),
    ]);

    fn event(
        _: &mut Self,
        _: &seat::ZwpTabletSeatV2,
        _: seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<tool::ZwpTabletToolV2, ()> for Logger {
    fn event(
        _: &mut Self,
        _: &tool::ZwpTabletToolV2,
        event: tool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use tool::Event::*;

        match event {
            Type { tool_type } => eprintln!("tablet type {tool_type:?}"),
            ProximityIn { .. } => eprintln!("tablet in"),
            ProximityOut => eprintln!("tablet out"),
            Motion { x, y } => eprintln!("tablet motion {x:.0} {y:.0}"),
            Pressure { pressure } => eprintln!("tablet pressure {pressure}"),
            Down { .. } => eprintln!("tablet down"),
            Up => eprintln!("tablet up"),
            Button { button, state, .. } => eprintln!("tablet button {button} {state:?}"),
            Frame { .. } => eprintln!("tablet frame"),
            _ => {}
        }
    }
}

impl Dispatch<pad::ZwpTabletPadV2, ()> for Logger {
    wayland_client::event_created_child!(Logger, pad::ZwpTabletPadV2, [
        0 => (group::ZwpTabletPadGroupV2, ()),
    ]);

    fn event(
        _: &mut Self,
        _: &pad::ZwpTabletPadV2,
        event: pad::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use pad::Event::*;

        match event {
            Enter { .. } => eprintln!("pad enter"),
            Leave { .. } => eprintln!("pad leave"),
            Button { button, state, .. } => eprintln!("pad button {button} {state:?}"),
            _ => {}
        }
    }
}
