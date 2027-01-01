use super::{tablet, tool_v2, *};
use stilra_input::tablet::ToolKind;
use wm_seat_model::tablet::Tool;

pub(super) fn announce(
    seat: &seat::ZwpTabletSeatV2,
    client: &Client,
    display: &DisplayHandle,
    name: &str,
    pressure: bool,
) -> Option<Tool> {
    let version = seat.version();
    let tablet = client
        .create_resource::<tablet::ZwpTabletV2, _, State>(display, version, Data(()))
        .ok()?;
    seat.tablet_added(&tablet);
    tablet.name(name.to_owned());
    tablet.done();
    let kind = ToolKind::Pen;
    let object = announce_kind(seat, client, display, kind, pressure)?;

    Some(Tool::new(tablet, object, pressure))
}

pub(super) fn announce_kind(
    seat: &seat::ZwpTabletSeatV2,
    client: &Client,
    display: &DisplayHandle,
    kind: ToolKind,
    pressure: bool,
) -> Option<tool_v2::ZwpTabletToolV2> {
    let object = client
        .create_resource::<tool_v2::ZwpTabletToolV2, _, State>(display, seat.version(), Data(()))
        .ok()?;
    seat.tool_added(&object);
    object._type(match kind {
        ToolKind::Pen => tool_v2::Type::Pen,
        ToolKind::Eraser => tool_v2::Type::Eraser,
        ToolKind::Airbrush => tool_v2::Type::Airbrush,
        ToolKind::Mouse => tool_v2::Type::Mouse,
        ToolKind::Lens => tool_v2::Type::Lens,
    });

    if pressure && !matches!(kind, ToolKind::Mouse | ToolKind::Lens) {
        object.capability(tool_v2::Capability::Pressure);
    }

    object.done();
    Some(object)
}
