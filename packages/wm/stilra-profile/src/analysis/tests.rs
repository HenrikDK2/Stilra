use super::*;
use crate::list;

#[test]
fn distribution_uses_nearest_rank() {
    let result = distribution(vec![
        Value::Int(3),
        Value::Null,
        Value::Int(1),
        Value::Int(2),
    ]);
    assert_eq!(result["samples"], Value::Int(3));
    assert_eq!(result["p50"], Value::Int(2));
    assert_eq!(result["p99"], Value::Int(3));
    assert_eq!(distribution(Vec::new()), Value::Null);
    assert_eq!(key(&Value::Float(2.0)), key(&Value::Int(2)));
    assert_eq!(json_key(&list![1].items()[0]), "1");
}

#[test]
fn distributions_preserve_zero_numeric_types_and_rank_boundaries() {
    let large = Value::Big(1 << 80);
    let result = distribution([Value::Null, Value::Float(0.0), Value::Int(0), large.clone()]);
    assert_eq!(result["samples"], Value::Int(3));
    assert_eq!(result["p50"], Value::Int(0));
    assert_eq!(result["max"], large);
    assert_eq!(distribution([Value::Null, Value::Null]), Value::Null);
    let tied = distribution([Value::Float(2.0), Value::Int(2)]);
    assert_eq!(tied["p50"], Value::Float(2.0));
    assert_eq!(tied["max"], Value::Int(2));
    assert_eq!(
        distribution((0..=100).map(Value::Int)),
        obj! { "samples" => 101, "p50" => 50, "p95" => 95, "p99" => 99, "max" => 100 },
    );
    let names: Vec<_> = result.entries().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["samples", "p50", "p95", "p99", "max"]);
}

#[test]
fn frame_time_preserves_truthy_duration_and_compose_fallback() {
    for (duration, compose, expected) in [
        (Value::Null, Value::Null, Value::Int(0)),
        (Value::Int(0), Value::Int(7), Value::Int(7)),
        (Value::Null, Value::Float(2.5), Value::Float(2.5)),
        (Value::Int(-3), Value::Int(7), Value::Int(-3)),
        (Value::Float(1.5), Value::Int(7), Value::Float(1.5)),
    ] {
        let frame =
            obj! { "duration_ns" => duration, "stages_ns" => obj! { "compose" => compose } };
        assert_eq!(frame_time(&frame), expected);
    }
}

#[test]
fn missed_time_uses_each_reason_stage_and_falls_back_for_zero_or_unknown() {
    for (reason, stage) in [
        ("compose_over_budget", "compose"),
        ("repaint_timer_late", "timer_late"),
        ("fence", "fence"),
        ("scanout", "flip"),
    ] {
        let mut stages = obj! {};
        stages.set(stage, 9);
        let mut frame = obj! { "duration_ns" => 3, "miss_reason" => reason, "stages_ns" => stages };
        assert_eq!(missed_time(&frame), Value::Int(9));
        frame.set("stages_ns", obj! { stage => 0 });
        assert_eq!(missed_time(&frame), Value::Int(3));
    }
    for reason in [Value::Null, Value::Int(1), Value::from("unknown")] {
        let frame = obj! { "miss_reason" => reason, "stages_ns" => obj! { "compose" => 7 } };
        assert_eq!(missed_time(&frame), Value::Int(7));
    }
}
