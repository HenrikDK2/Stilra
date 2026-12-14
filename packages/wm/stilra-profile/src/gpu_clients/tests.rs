use super::*;

#[test]
fn buffer_format_preserves_low_bytes_and_value_conversion() {
    let packed = (i128::from(u32::from_le_bytes(*b"XR24")) << 32) | 2;
    for (value, format, kind) in [
        (Value::from(packed), "XR24", Value::from("dmabuf")),
        (
            Value::Big((1 << 100) + packed),
            "XR24",
            Value::from("dmabuf"),
        ),
        (
            Value::Big(0xff41_8000_0000_0002),
            "\0\u{fffd}A\u{fffd}",
            Value::from("dmabuf"),
        ),
        (
            Value::Int(-1),
            "\u{fffd}\u{fffd}\u{fffd}\u{fffd}",
            Value::Null,
        ),
        (Value::Null, "\0\0\0\0", Value::Null),
        (Value::from("unknown"), "\0\0\0\0", Value::Null),
        (Value::Float(1.0), "\0\0\0\0", Value::from("shm")),
        (Value::Bool(true), "\0\0\0\0", Value::from("shm")),
    ] {
        let args =
            obj! { "arg1" => value, "arg2" => Value::Null, "arg3" => (1920_i128 << 32) | 1080 };
        assert_eq!(
            Value::Dict(clients::buffer_info(&args)),
            obj! { "type" => kind, "format" => format, "modifier" => Value::Null,
            "width" => 1920, "height" => 1080 },
        );
    }
}

#[test]
fn pass_summary_aggregates_complete_frames_in_sorted_stage_order() {
    let events: Vec<_> = [
        ("gpu-scene-surface", 1, 30),
        ("gpu-scene-surface", 1, 10),
        ("gpu-output", 1, 60),
        ("gpu-scene-surface", 2, 120),
        ("gpu-output", 2, 80),
        ("gpu-scene-surface", 3, 999),
    ]
    .into_iter()
    .map(|(name, frame, time)| {
        obj! { "name" => name, "ph" => "X", "pid" => 7,
        "args" => obj! { "arg0" => frame, "arg1" => time } }
        .into()
    })
    .collect();
    let summary = pass_summary(&events);
    assert_eq!(
        summary,
        obj! {
            "gpu-output" => obj! { "samples" => 2, "p50" => 60, "p95" => 80,
                "p99" => 80, "max" => 80, "share_percent" => 14000.0 / 300.0 },
            "gpu-scene" => obj! { "samples" => 2, "p50" => 40, "p95" => 120,
                "p99" => 120, "max" => 120, "share_percent" => 16000.0 / 300.0 },
        },
    );
    let names: Vec<_> = summary.entries().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["gpu-output", "gpu-scene"]);
}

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
