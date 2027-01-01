//! Profiler instants of the requests scanout builds and the commits that carry them.
use super::device::Device;
use super::request;
use crate::state::State;
use std::io;
use stilra_sys::time::monotonic_ns;
use stilra_trace::profile;

pub(crate) use wm_kms_scanout::reuse::EBUSY;

pub(crate) fn direct(state: &State, primary_fb: Option<u32>) {
    profile::observe(false, || {
        primary_fb?;
        let plan = state.direct.planes.as_ref()?.current()?;
        let crate::render::planes::Primary::Scanout(id) = plan.primary else {
            return None;
        };

        Some((
            "frame-direct",
            [state.clock.seq.wrapping_add(1), u64::from(id), 0, 0],
        ))
    });
}

pub(crate) fn atomic(
    sequence: u64,
    test_only: bool,
    commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if !profile::enabled() {
        return commit();
    }

    let start = monotonic_ns();
    let result = commit();

    let status = match &result {
        Ok(()) => 0,
        Err(error) if error.raw_os_error() == Some(EBUSY) => 1,
        Err(_) => 2,
    };

    profile::interval(
        "frame-atomic",
        start,
        monotonic_ns().saturating_sub(start),
        [sequence, status, u64::from(test_only), 0],
    );
    result
}

pub(crate) fn test_planes(
    device: &mut (impl Device + ?Sized),
    request: &[request::Assignment],
    current: u64,
) -> io::Result<()> {
    atomic(current.wrapping_add(1), true, || device.test(request))
}
