//! Pointing and touch devices: evdev records go to shared decoders.

use super::Session;
use crate::{
    input_devices::{PadGeometry, Spec},
    state::State,
};

use stilra_input::{
    Raw, codes,
    tablet::{ABS_PRESSURE, PAD_AXES, PAD_BUTTON_COUNT, PAD_BUTTON_FIRST, PadAxes, TabletAxes},
    touchscreen::Range,
};

use stilra_sys_display::evdev::{self, Kind};
use wayland_server::protocol::wl_pointer::ButtonState;

const ABS_MT_POSITION_X: usize = 0x35;
/// Touchpad width assumed, in millimetres, when the driver reports no resolution.
const ASSUMED_WIDTH_MM: i32 = 100;

/// A device decoded by `input_devices`; registered on its first event.
pub(super) struct Routed {
    name: String,
    spec: Spec,
    id: Option<usize>,
    pub keyboard: bool,
}

impl Routed {
    /// `None` for devices wm does not read, `Some(None)` for keyboards, which
    /// the session decodes itself.
    pub fn classify(
        kind: Kind,
        name: &str,
        device: &evdev::Device,
        caps: &evdev::Capabilities,
    ) -> Option<Option<Self>> {
        let spec = match kind {
            Kind::Keyboard if !caps.mouse_events() => return Some(None),
            Kind::Keyboard | Kind::Mouse => match (
                axis_range(device, codes::ABS_X),
                axis_range(device, codes::ABS_Y),
            ) {
                (Some(x), Some(y)) => Spec::AbsoluteMouse([x, y]),
                _ => Spec::Mouse,
            },
            Kind::Touchpad => Spec::Touchpad(pad_geometry(device)),
            Kind::Touchscreen => screen_geometry(device)?,
            Kind::Tablet => Spec::Tablet(TabletAxes {
                x: axis_range(device, codes::ABS_X)?,
                y: axis_range(device, codes::ABS_Y)?,
                pressure: axis_range(device, ABS_PRESSURE),
            }),
            Kind::TabletPad => {
                let mask = (0..PAD_BUTTON_COUNT)
                    .filter(|&index| caps.has_key(usize::from(PAD_BUTTON_FIRST + index)))
                    .fold(0, |mask, index| mask | (1 << index));

                Spec::TabletPad(PadAxes {
                    buttons: mask,
                    axes: PAD_AXES.map(|axis| axis_range(device, axis)),
                })
            }
        };

        Some(Some(Self {
            name: name.to_owned(),
            spec,
            id: None,
            keyboard: kind == Kind::Keyboard,
        }))
    }

    pub fn register(&mut self, state: &mut State) {
        self.id = Some(state.add_input_device(&self.name, self.spec));
    }

    pub fn pointer(&self) -> bool {
        matches!(
            self.spec,
            Spec::Mouse | Spec::AbsoluteMouse(_) | Spec::Touchpad(_)
        )
    }

    pub fn touch(&self) -> bool {
        matches!(self.spec, Spec::Touchscreen { .. } | Spec::Touchpad(_))
    }
}

fn axis_range(device: &evdev::Device, axis: u16) -> Option<Range> {
    let axis = device.absolute_range(usize::from(axis)).ok()?;

    (axis.maximum > axis.minimum).then_some(Range {
        minimum: axis.minimum,
        maximum: axis.maximum,
    })
}

fn screen_geometry(device: &evdev::Device) -> Option<Spec> {
    let range = |axis| axis_range(device, axis);

    if let (Some(x), Some(y)) = (
        range(codes::ABS_MT_POSITION_X),
        range(codes::ABS_MT_POSITION_Y),
    ) {
        return Some(Spec::Touchscreen {
            x,
            y,
            single: false,
        });
    }

    Some(Spec::Touchscreen {
        x: range(codes::ABS_X)?,
        y: range(codes::ABS_Y)?,
        single: true,
    })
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
        width: range.maximum,
        vertical: axis_range(device, codes::ABS_MT_POSITION_Y),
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

        let Some(device) = self.inputs[slot].as_ref() else {
            return;
        };

        let Some(id) = device.routed.as_ref().and_then(|route| route.id) else {
            return;
        };

        let monotonic = stilra_trace::profile::enabled()
            && batch
                .first()
                .and_then(|event| device.device.event_timestamp_ns(event))
                .is_some();
        state.device_records_from(id, &records[..batch.len().min(records.len())], monotonic);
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
        state.cancel_touch_device(id);
        state.cancel_device_swipe(id, time);
        state.serial = state.serial.wrapping_add(1);
        state.seat.handlers.tablets.remove(id, state.serial, time);

        for code in state.seat.devices.remove(id) {
            state.pointer_button(time, u32::from(code), ButtonState::Released);
        }
    }
}
