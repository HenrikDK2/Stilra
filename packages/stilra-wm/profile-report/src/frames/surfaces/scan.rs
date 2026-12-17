use std::collections::HashMap;
use stilra_trace::profile::Sample;

use crate::frames::gauges::Device;

#[derive(Default)]
pub(in crate::frames) struct Commits {
    pub first_applied: Option<u64>,
    pub last_applied: Option<u64>,
    pub last_received: Option<u64>,
    pub buffer_ready: Option<u64>,
    pub input: Option<u64>,
    /// Kernel arrival and commit receipt of the input behind `input`.
    pub input_arrival: Option<u64>,
    pub input_received: Option<u64>,
    /// The device type and dispatch id of the input behind `input`.
    pub input_source: Option<(Device, u64)>,
    pub input_dispatch_delay: Option<u64>,
    pub device_delay: Option<u64>,
    pub longest_ready: Option<u64>,
    pub oldest_received: Option<u64>,
    pub oldest_surface: Option<u64>,
    /// Commits received while their surface was absent from the frames.
    pub hidden: u64,
}

/// Maps each frame to the time it was presented.
pub(super) fn page_flips(samples: &[Sample]) -> HashMap<u64, u64> {
    samples
        .iter()
        .filter(|sample| sample.name == "page-flip")
        .map(|sample| (sample.args[0], sample.args[1]))
        .collect()
}

/// For an enabled dispatch sample, the kernel arrival time if it is plausible.
pub(super) fn dispatch_arrival(sample: &Sample) -> Option<(Device, Option<u64>)> {
    let device = if sample.name == "key-dispatch" {
        Device::Keyboard
    } else {
        Device::Mouse
    };
    let enabled = if sample.name == "pointer-dispatch" {
        sample.args[1] != 0
    } else {
        sample.args[2] != 0
    };
    enabled.then(|| {
        let time = sample.args[3];
        (
            device,
            (time != 0 && time <= sample.timestamp_ns).then_some(time),
        )
    })
}
