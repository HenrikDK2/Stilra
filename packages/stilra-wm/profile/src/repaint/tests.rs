use super::*;
use crate::{list, obj};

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

#[test]
fn enclosing_dispatch_is_clipped_to_repaint() {
    let mut frames = [missed(0, 0)];
    let events = [obj! {"name"=>"event-handler","ph"=>"X","ts"=>0,"dur"=>4,"tid"=>1}.into()];
    evidence(&events, &mut frames);
    assert_eq!(frames[0]["cause_span_ns"].i(), 1000);
}
