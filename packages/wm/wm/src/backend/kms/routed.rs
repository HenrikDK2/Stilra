//! Mice and touchpads: evdev records go to the shared device decoders.

use super::Session;
use crate::{
    input_devices::{PadGeometry, Spec},
    state::State,
};

use stilra_input::Raw;
use stilra_sys::evdev::{self, Kind};
use wayland_server::protocol::wl_pointer::ButtonState;

const ABS_MT_POSITION_X: usize = 0x35;
/// Touchpad width assumed, in millimetres, when the driver reports no resolution.
const ASSUMED_WIDTH_MM: i32 = 100;

/// A device decoded by `input_devices`; registered on its first event.
pub(super) struct Routed {
    name: String,
    spec: Spec,
    id: Option<usize>,
}

impl Routed {
    /// `None` for devices wm does not read, `Some(None)` for keyboards, which
    /// the session decodes itself.
    pub fn classify(kind: Kind, name: &str, device: &evdev::Device) -> Option<Option<Self>> {
        let spec = match kind {
            Kind::Keyboard => return Some(None),
            Kind::Mouse => Spec::Mouse,
            Kind::Touchpad => Spec::Touchpad(pad_geometry(device)),
            Kind::Touchscreen | Kind::Tablet | Kind::TabletPad => return None,
        };

        Some(Some(Self {
            name: name.to_owned(),
            spec,
            id: None,
        }))
    }
}

/// Reads the pad size and resolution; both axes share the horizontal range if one fails.
fn pad_geometry(device: &evdev::Device) -> PadGeometry {
    let range = device.absolute_range(ABS_MT_POSITION_X).unwrap_or_default();
    let width = (range.maximum - range.minimum).max(1);

    let per_mm = if range.resolution > 0 {
        range.resolution
    } else {
        (width / ASSUMED_WIDTH_MM).max(1)
    };
    let vertical = device
        .absolute_range(ABS_MT_POSITION_X + 1)
        .unwrap_or_default();

    PadGeometry {
        width,
        units_per_mm_x: per_mm,
        units_per_mm_y: if vertical.resolution > 0 {
            vertical.resolution
        } else {
            per_mm
        },
    }
}

impl Session<'_> {
    /// Decodes a batch of records of a routed device and moves the hardware cursor.
    pub(super) fn route_records(
        &mut self,
        slot: usize,
        batch: &[evdev::InputEvent],
        state: &mut State,
    ) {
        let mut records = [Raw::default(); 32];

        for (record, event) in records.iter_mut().zip(batch) {
            *record = Raw {
                time_us: (event.seconds * 1_000_000 + event.microseconds) as u64,
                kind: event.kind,
                code: event.code,
                value: event.value,
            };
        }

        let Some(routed) = self.inputs[slot].as_mut().and_then(|d| d.routed.as_mut()) else {
            return;
        };

        let id = *routed
            .id
            .get_or_insert_with(|| state.devices.add(&routed.name, routed.spec));

        state.device_records(id, &records[..batch.len().min(records.len())]);
        self.cursor_moved = true;
        self.cursor.x = state.host.position.0 as i32;
        self.cursor.y = state.host.position.1 as i32;
    }

    /// Releases the buttons a routed device held when it went away.
    pub(super) fn forget_routed(&mut self, slot: usize, state: &mut State) {
        let id = self.inputs[slot]
            .as_mut()
            .and_then(|d| d.routed.as_mut())
            .and_then(|routed| routed.id.take());

        let Some(id) = id else {
            return;
        };

        let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        for code in state.devices.remove(id) {
            state.pointer_button(time, u32::from(code), ButtonState::Released);
        }
    }
}
