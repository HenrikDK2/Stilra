use super::*;
use stilra_sys_vulkan_device::device_selection::{VK_DRIVER_ID_MESA_LLVMPIPE, is_lavapipe_driver};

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
        "stilra-sys-vulkan unit tests remain instrumented"
    );
    assert!(
        should_instrument_for(false, true, true),
        "lavapipe with bench registration stays instrumented"
    );
}

#[test]
fn lavapipe_driver_id_matches_mesa_llvmpipe_only() {
    assert!(is_lavapipe_driver(VK_DRIVER_ID_MESA_LLVMPIPE));
    assert!(!is_lavapipe_driver(0));
    assert!(!is_lavapipe_driver(3));
    assert!(!is_lavapipe_driver(6));
}

#[test]
fn register_bench_enables_instrumentation_gate_idempotently() {
    register_bench();
    register_bench();
    assert!(BENCH_REGISTERED.load(Relaxed));
    assert!(should_instrument_for(
        false,
        false,
        BENCH_REGISTERED.load(Relaxed)
    ));
}
