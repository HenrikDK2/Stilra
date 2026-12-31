#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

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

#[test]
fn growth_never_crosses_start_ticks() {
    let samples:Vec<_>=(0..3_i64).map(|i|obj!{"mono_ns"=>i*6000000000,"processes"=>vec![obj!{"pid"=>3,"started"=>i/2,"name"=>"wm","pss_kib"=>1000+i*50000}]}).collect();
    let context = Context::new(&[], &Value::Null, &Value::Null, &samples, &[]);
    assert!(process::memory_growth(&context, &Value::Null, &[], &[]).is_empty());
}
#[test]
fn drag_survives_bucket_boundary() {
    let mut events = vec![Rc::new(
        obj! {"ts"=>1,"ph"=>"i","name"=>"pointer-button-dispatch","args"=>obj!{"arg1"=>272,"arg2"=>1}},
    )];
    for i in 0..5 {
        events.push(Rc::new(
            obj! {"ts"=>510000+i,"ph"=>"i","name"=>"pointer-dispatch"},
        ));
    }

    let capture = obj! {"start_mono_ns"=>1,"duration_ns"=>1000000000};
    let context = Context::new(&events, &capture, &Value::Null, &[], &[]);
    assert!(crate::episodes::detect(&context)[1].label.contains("drag"));
}

#[test]
fn interleaved_outputs_compare_only_their_own_previous_commits() {
    let frames:Vec<_>=(0..200).map(|i|obj!{"frame_ns"=>i+1,"output"=>if i%2==0{"B"}else{"A"},"surfaces"=>vec![obj!{"surface_id"=>1,"commit_sequence"=>if i%2==0{1}else{i}}]}).collect();
    let capture = obj! {"start_mono_ns"=>0,"duration_ns"=>201};
    let context = Context::new(&[], &capture, &Value::Null, &[], &frames);
    let result = no_change_frames(&context, &Value::Null, &[], &[]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].get("culprit").unwrap()["output"].s(), "B");
}
