//! Records of routed devices go to the shared decoders.

use crate::backend::kms::seat::Seat;
use crate::input::input_devices::apply::DeviceApplyState as _;
use crate::input::input_devices::lifecycle::DeviceLifecycleState as _;
use crate::state::State;
use stilra_input::Raw;
use stilra_sys_display::evdev;
use wm_backend_kms::routed::{Routed, event_time_us};

impl Seat<'_> {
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
                time_us: event_time_us(event),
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

        state.remove_input_device(id);
    }
}

/// Hands the device to the shared decoders.
pub(in crate::backend::kms) fn register(routed: &mut Routed, state: &mut State) {
    routed.id = Some(state.add_input_device(&routed.name, routed.spec));
}
