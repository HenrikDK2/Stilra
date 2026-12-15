use super::*;
use std::rc::Rc;

#[test]
fn current_dispatch_spans_and_legacy_markers_both_prevent_false_idle() {
    let capture = obj! {"start_mono_ns" => 1000,"duration_ns" => 500_000_000};
    for phase in ["X", "i"] {
        for name in [
            "key-dispatch",
            "pointer-button-dispatch",
            "pointer-dispatch",
        ] {
            let events = [Rc::new(
                obj! {"name" => name,"ph" => phase,"dur" => 5,"ts" => 10},
            )];
            let context = Context::new(&events, &capture, &Value::Null, &[], &[]);
            assert_ne!(crate::episodes::detect(&context)[0].label, "idle");
        }
    }
}

#[test]
fn input_without_frames_does_not_trigger_idle_wakeups() {
    let capture = obj! {"start_mono_ns" => 1000,"duration_ns" => 3_000_000_000_i64};
    let mut events = Vec::new();
    for index in 0..60 {
        for name in ["event-handler", "pointer-dispatch"] {
            events.push(Rc::new(
                obj! {"name" => name,"ph" => "X","tid" => 1,"dur" => 5,"ts" => 10 + index * 50000},
            ));
        }
    }
    let context = Context::new(&events, &capture, &Value::Null, &[], &[]);
    let active = &crate::episodes::detect(&context)[0];
    assert_eq!(active.label, "pointer motion");
    assert!(idle_episode(&context, active, &Value::Null).is_none());
    events.retain(|event| event["name"].s() == "event-handler");
    let context = Context::new(&events, &capture, &Value::Null, &[], &[]);
    let quiet = &crate::episodes::detect(&context)[0];
    assert!(idle_episode(&context, quiet, &Value::Null).is_some());
}

#[test]
fn independent_peaks_keep_their_own_geometry_and_process_generation() {
    let gauge = |name: &str, bytes: i64, height: i64, start: i64| {
        Rc::new(obj! {
            "name" => name,"pid" => 3,"process_start_ticks" => start,"ts" => 10,
            "args" => obj! {"id" => 2,"value" => bytes,"width" => 1656,"height" => height},
        })
    };
    let context = Context::new(&[], &Value::Null, &Value::Null, &[], &[]);
    for start in [1, 2] {
        let events = [
            gauge("memory:Surface parked unscaled pixels", 8465472, 1278, 1),
            gauge("memory:Surface parked unscaled pixels", 1024, 10, 1),
            gauge("memory:Surface Vulkan texture", 6283264, 942, start),
        ];
        let memory = crate::memory::summarize(&[], &events, &Value::Null, &Value::Null);
        let result = duplicate_copy(&context, &obj! {"memory" => memory}, &[], &[]);
        if start == 2 {
            assert!(result.is_empty());
            continue;
        }
        let row = Value::Dict(result[0].clone());
        assert!(row["symptom"].s().contains("1656×1278"));
        assert!(row["symptom"].s().contains("1656×942"));
        assert!(row["fix"].s().contains("parked source"));
    }
}
