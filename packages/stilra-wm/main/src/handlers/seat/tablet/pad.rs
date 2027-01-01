use super::{group, pad_v2, *};
use stilra_input::tablet::PadAxes;
use wm_seat_model::tablet::Pad;

pub(super) fn announce(
    seat: &seat::ZwpTabletSeatV2,
    client: &Client,
    display: &DisplayHandle,
    axes: PadAxes,
) -> Option<Pad> {
    let version = seat.version();
    let object = client
        .create_resource::<pad_v2::ZwpTabletPadV2, _, State>(display, version, Data(()))
        .ok()?;
    let group = client
        .create_resource::<group::ZwpTabletPadGroupV2, _, State>(display, version, Data(()))
        .ok()?;
    let rings = [0, 1].map(|index| {
        axes.axes[index].and_then(|_| {
            client
                .create_resource::<ring::ZwpTabletPadRingV2, _, State>(display, version, Data(()))
                .ok()
        })
    });
    let strips = [2, 3].map(|index| {
        axes.axes[index].and_then(|_| {
            client
                .create_resource::<strip::ZwpTabletPadStripV2, _, State>(display, version, Data(()))
                .ok()
        })
    });
    let buttons = axes.buttons.count_ones();
    seat.pad_added(&object);
    object.buttons(buttons);
    object.group(&group);
    group.buttons((0..buttons).flat_map(u32::to_ne_bytes).collect());

    for ring in rings.iter().flatten() {
        group.ring(ring);
    }

    for strip in strips.iter().flatten() {
        group.strip(strip);
    }

    group.modes(1);
    group.done();
    object.done();

    Some(Pad::new(object, group, rings, strips))
}
