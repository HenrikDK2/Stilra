use super::*;
use crate::list;

fn missed(kms_end: i64, gpu_done: i64) -> Value {
    obj! {
        "primary_cause" => "unobserved",
        "missed_vblank" => true,
        "repaint_deadline_ns" => 1000,
        "repaint_wake_ns" => 2000,
        "frame_ns" => 2000,
        "target_vblank_ns" => 5000,
        "presented_ns" => 9000,
        "gpu_done_ns" => gpu_done,
        "kms_atomic" => list![
            obj! { "test_only" => true, "result" => "ok", "end_ns" => 99999 },
            obj! { "test_only" => false, "result" => "ok", "end_ns" => kms_end },
        ],
    }
}

#[test]
fn unobserved_misses_split_into_kms_and_presentation_slips() {
    let mut frames = vec![missed(6000, 4000), missed(4500, 4000), missed(4500, 5500)];
    evidence(&[], &mut frames);
    assert_eq!(frames[0]["primary_cause"].s(), "kms-submit-late");
    assert_eq!(frames[0]["cause_span_ns"], Value::Int(1000));
    assert_eq!(frames[1]["primary_cause"].s(), "presentation-slip");
    assert_eq!(frames[1]["cause_span_ns"], Value::Int(4500));
    assert_eq!(frames[2]["primary_cause"].s(), "unobserved");
}

#[test]
fn blocking_work_prefers_specific_work() {
    let span = |name: &str, ts: f64, dur: f64| {
        obj! { "name" => name, "ph" => "X", "ts" => ts, "dur" => dur, "args" => obj! {} }
    };

    let wait = span("syncobj-wait", 1.1, 0.8);
    let handler = span("event-handler", 1.0, 0.95);
    let mut frames = vec![missed(0, 0)];
    frames[0].set("primary_cause", "deadline-plan");
    evidence(&[wait.into(), handler.into()], &mut frames);
    assert_eq!(frames[0]["primary_cause"].s(), "fence-wait");
    assert_eq!(frames[0]["cause_span_ns"], Value::Int(800));
    assert_eq!(frames[0]["contributing_causes"], list!["deadline-plan"]);
}

fn event(name: &str, duration: i64, args: Value) -> crate::events::Event {
    obj! { "name" => name, "ph" => "X", "ts" => 10, "dur" => duration, "args" => args }.into()
}

fn buffer() -> crate::events::Event {
    event(
        "surface-buffer",
        0,
        obj! {
            "arg0" => 7, "arg1" => (i128::from(u32::from_le_bytes(*b"XR24")) << 32) | 2,
            "arg2" => Value::Null,
        },
    )
}

#[test]
fn surface_paths_keep_readback_override_local_and_preserve_first_ties() {
    let events = [
        buffer(),
        event(
            "surface-readback",
            2,
            obj! {
                "arg0" => 7, "arg1" => u32::from_le_bytes(*b"AR24"), "arg2" => 99, "arg3" => 1,
            },
        ),
        event(
            "surface-readback",
            2,
            obj! { "arg0" => 8, "arg1" => -1, "arg2" => 123 },
        ),
        event("surface-resample", 3, obj! { "arg0" => 7 }),
        event("surface-resample", 3, obj! { "arg0" => 8 }),
    ];
    assert_eq!(
        surface_paths(&events),
        list![
            obj! { "path" => "readback", "surface" => 7, "reason" => "no CPU mapping",
            "format" => "AR24", "modifier" => 99, "duration_ns" => 2000 },
            obj! { "path" => "readback+cpu-scale", "surface" => 7,
            "reason" => "CPU resample to physical placement", "format" => "XR24",
            "modifier" => Value::Null, "duration_ns" => 3000 },
        ]
    );
}

#[test]
fn surface_paths_reset_readback_after_apply_and_ignore_nonpositive_work() {
    let events = [
        buffer(),
        event("surface-readback", 2, obj! { "arg0" => 7, "arg1" => 0 }),
        event("surface-resample", 2, obj! { "arg0" => 7 }),
        event("surface-applied", 0, obj! { "arg0" => 7 }),
        event("surface-resample", 3, obj! { "arg0" => 7 }),
    ];
    let paths = surface_paths(&events);
    assert_eq!(paths.items()[0]["format"], Value::from("XR24"));
    assert_eq!(paths.items()[0]["reason"], Value::from("host-copy import"));
    assert_eq!(paths.items()[1]["path"], Value::from("cpu-scale"));
    assert_eq!(paths.items()[1]["duration_ns"], Value::Int(3000));
    assert_eq!(
        surface_paths(&[
            event("surface-readback", 0, obj! {}),
            event("surface-resample", -1, obj! {}),
        ]),
        list![]
    );
}
