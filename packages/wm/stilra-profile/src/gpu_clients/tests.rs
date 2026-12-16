use super::*;

#[test]
fn clock_summary_uses_compose_fallback_and_preserves_zero_samples() {
    let samples = [
        obj! { "device" => "gpu", "mono_ns" => 200, "core_mhz" => 0, "busy_percent" => 0 },
        obj! { "device" => "gpu", "mono_ns" => 100, "core_mhz" => 100, "memory_mhz" => 400 },
    ];
    let frames = [
        obj! { "frame_ns" => 150, "duration_ns" => 0, "stages_ns" => obj! { "compose" => 10 } },
        obj! { "frame_ns" => 200, "duration_ns" => 20, "stages_ns" => obj! { "compose" => 999 } },
    ];
    let clocks = clock_summary(&samples, &frames);
    assert_eq!(clocks["gpu"]["other"]["core_mhz"]["max"], Value::Int(100));
    assert_eq!(clocks["gpu"]["slow"]["frames"], Value::Int(1));
    assert_eq!(
        clocks["gpu"]["slow"]["core_mhz"],
        obj! { "samples" => 1, "p50" => 0, "p95" => 0, "p99" => 0, "max" => 0 },
    );
    assert_eq!(clocks["gpu"]["slow"]["memory_mhz"], Value::Null);
    let groups: Vec<_> = clocks["gpu"]
        .entries()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(groups, ["other", "slow"]);
}
