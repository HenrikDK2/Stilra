//! Pointing devices: decoders and settings live in `wm_input::devices`; their
//! events reach `State` through `apply`; `source` feeds fake devices to flows.

pub(crate) mod apply;
pub(crate) mod lifecycle;
pub(crate) mod source;
pub(crate) mod touch;

pub(crate) use wm_input::devices::*;

/// What device removal and reset ask of event delivery (`apply`).
trait DeviceApplyStateParent {
    fn apply_input(
        &mut self,
        id: usize,
        time: u32,
        raw_time: u64,
        event: stilra_input::Event,
        monotonic: bool,
    );
}
