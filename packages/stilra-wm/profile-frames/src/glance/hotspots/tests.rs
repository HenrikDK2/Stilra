use super::*;
use std::rc::Rc;

#[test]
fn nested_spans_keep_elapsed_wait_and_owner_costs_separate() {
    let capture = obj! {"wm_pid" => 1,"start_mono_ns" => 1000,"duration_ns" => 200_000,"clock_domain" => "linux-clock-monotonic"};
    let span = |name: &str, ts: i64, dur: i64| {
        Rc::new(
            obj! {"name" => name,"ts" => ts,"dur" => dur,"ph" => "X","tid" => 1,"args" => obj! {"arg0" => 7,"arg1" => 42}},
        )
    };
    let events = [
        span("event-handler", 2, 100),
        span("client-commit", 3, 80),
        span("fence", 4, 30),
        span("prepare-draw", 90, 10),
    ];
    let context = Context::new(&events, &capture, &Value::Null, &[], &[]);
    let phase = obj! {"status" => "observed","name" => "start","start_ns" => 1000,"end_ns" => 5000,"checkpoints" => obj! {"identity_status" => "matched"}};
    let data = obj! {"memory" => obj! {"phase_diagnostics" => obj! {"phases" => obj! {"rows" => vec![phase.clone(),phase]}}}};
    let result = summarize(&context, &data);
    let whole = &result["capture"];
    assert_eq!(whole["handlers"].i(), 1);
    assert_eq!(whole["work"][0]["self_ns"].i(), 50_000);
    assert_eq!(whole["surfaces"][0]["owner"]["pid"].i(), 42);
    assert_eq!(whole["wait"][0]["peak_start_ns"].i(), 4000);
    assert_eq!(result["phases"][0]["work"].items().len(), 2);
    assert_eq!(result["phases"][0]["wait"][0]["self_ns"].i(), 30_000);
    assert!(markdown(&result).join(" ").contains("out-of-capture"));
    assert!(dispatch(whole).contains("10.00 µs/handler"));
    assert_eq!(result["phases"][1]["status"].s(), "unavailable");
    assert!(markdown(&result).join("\n").contains("before_draw"));
}

#[test]
fn missing_handler_thread_does_not_identify_a_hotspot() {
    let context = Context::new(&[], &Value::Null, &Value::Null, &[], &[]);
    assert_eq!(
        summarize(&context, &Value::Null)["status"].s(),
        "unavailable"
    );
}
