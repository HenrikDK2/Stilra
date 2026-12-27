use super::*;
use crate::vk::device::driver_is_lavapipe;

#[test]
fn hardware_gpus_skip_instrumentation_unless_bench_or_test_requests_it() {
    assert!(
        !should_instrument_for(false, false, false),
        "real hardware GPU outside bench/test must skip sim_counters hooks"
    );
    assert!(
        should_instrument_for(false, true, false),
        "lavapipe stays instrumented for simulated GPU work counters"
    );
    assert!(
        should_instrument_for(false, false, true),
        "register_bench() enables instrumentation even on hardware GPUs"
    );
    assert!(
        should_instrument_for(true, false, false),
        "unit tests remain instrumented"
    );
}

#[test]
fn lavapipe_driver_detection_matches_llvmpipe_only() {
    assert!(driver_is_lavapipe("llvmpipe"));
    assert!(!driver_is_lavapipe("radv"));
    assert!(!driver_is_lavapipe("Intel open-source Mesa driver"));
    assert!(!driver_is_lavapipe(""));
}

#[test]
fn register_bench_enables_instrumentation_gate() {
    assert!(!BENCH_REGISTERED.load(Relaxed));
    register_bench();
    assert!(BENCH_REGISTERED.load(Relaxed));
    assert!(should_instrument_for(
        false,
        false,
        BENCH_REGISTERED.load(Relaxed)
    ));
}

#[test]
fn lavapipe_pipelines_mark_sim_counters_instrumented() {
    let Ok(device) = crate::vk::Device::open(0) else {
        return;
    };

    assert!(device.is_lavapipe());
    let _pipelines = crate::vk::QuadPipelines::new(std::rc::Rc::new(device)).unwrap();
    assert!(is_instrumented());
}
