#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn first_runtime_slot_is_neither_a_timeout_nor_a_timer_join() {
    let data = obj! {
        "component" => "files", "pid" => 1,
        "sources" => vec![obj! {"token" => 0},obj! {"token" => Value::Null,"name" => "idle-timeout"}, obj! {"token" => 2,"name" => "clock"}],
        "timers" => vec![obj! {"token" => 0},obj! {"token" => 2}],
    };
    let report = summarize_wakeups(&data, 1.);
    let rows = report["sources"].items();
    assert_eq!(rows[0]["name"].s(), "token 0");
    assert_eq!(rows[1]["name"].s(), "idle-timeout");
    assert_eq!(rows[2]["name"].s(), "clock");
    assert!(rows[0]["armed_at"].items().is_empty());
    assert_eq!(rows[2]["armed_at"].items().len(), 1);
    assert_eq!(report["unattached_timers"].items().len(), 1);
    assert_eq!(source_names(&data).len(), 1);
}

#[test]
fn process_names_do_not_identify_runtime_tokens() {
    let wake = |pid: i64, name: &str| {
        obj! {"component" => "files","pid" => pid,
        "sources" => vec![obj! {"token" => 3, "name" => name}]}
    };
    let wakes = [wake(1, "clock"), wake(2, "watch"), wake(2, "ambiguous")];
    let names = wake_names(&wakes);
    assert_eq!(names[&("files", 1)].as_ref().unwrap()["3"], "clock");
    assert!(names[&("files", 2)].is_none());
    assert!(process(&obj! {"component" => "files"}).is_none());
}

#[test]
fn timer_attempts_survive_absent_wakeups_and_unmeasured_handlers_stay_unknown() {
    let data = obj! {
        "component" => "wm", "pid" => 3,
        "sources" => vec![obj! {"token" => 2,"dispatches" => 0,"busy_ns" => 0}],
        "timers" => vec![obj! {"token" => 20,"arms" => 1},obj! {"token" => 21,"arms" => 1994,"file" => "coalesce.rs","line" => 156}],
    };
    let report = summarize_wakeups(&data, 4.);
    let lines = markdown(&obj! {"wakeups" => vec![report]}).join("\n");
    assert!(lines.contains("coalesce.rs:156 · 1994 timer programming attempts"));
    assert!(lines.contains("handlers unavailable"));
}

#[test]
fn queued_at_dump_is_independent_of_flush_threshold() {
    let mut session = obj! {"enabled" => true,"ram_flush_bytes" => 1048576};
    let text = |session: &Value| markdown(&obj! {"session" => session}).join("\n");
    assert!(text(&session).contains("queued at status read unknown"));
    session.set("queued_bytes", 39074992);
    assert!(text(&session).contains("flush threshold 1.0 MiB, queued at status read 39074992 B"));
}

#[test]
fn cpu_summary_labels_kernel_share_and_excluded_kernel_samples() {
    let sample = |kernel: i64| {
        vec![
            Value::from(1),
            Value::from(7),
            Value::from(0),
            Value::from(0),
            Value::from(kernel),
        ]
    };
    let data = |included: Value, rows: Vec<Vec<Value>>| {
        obj! {
            "component" => "wm", "pid" => 3, "status" => "mode=perf", "hz" => 100,
            "kernel_included" => included,
            "stacks" => vec![Value::from(vec![Value::from(0x1000)])],
            "samples" => rows.into_iter().map(Value::from).collect::<Vec<_>>(),
        }
    };
    let text = |data: &Value| {
        let cpu = cpu::summarize_cpu(data, &HashMap::new(), &HashMap::new(), 10.0);
        markdown(&obj! {"cpu" => vec![cpu]}).join("\n")
    };

    let included = data(
        true.into(),
        vec![sample(1), sample(1), sample(1), sample(0)],
    );
    assert!(
        text(&included).contains("kernel 75.0% / user 25.0% of samples (3 in kernel mode)"),
        "{}",
        text(&included)
    );
    let user_only = data(false.into(), vec![sample(0)]);
    assert!(text(&user_only).contains("kernel samples excluded"));
    let old = data(Value::Null, vec![sample(0)]);
    assert!(text(&old).contains("kernel/user split unavailable"));
}

#[test]
fn wakeup_data_keeps_every_source_and_timer_while_the_report_points_to_the_rest() {
    let sources: Vec<Value> = (0..30)
        .map(|token| obj! {"token" => token + 1, "name" => format!("src{token}")})
        .collect();
    let timers: Vec<Value> = (0..30)
        .map(|token| obj! {"token" => token + 1, "arms" => token, "file" => "t.rs", "line" => 1})
        .collect();
    let data = obj! {"component" => "wm", "pid" => 3, "sources" => sources, "timers" => timers};
    let report = summarize_wakeups(&data, 1.);
    assert_eq!(report["sources"].items().len(), 30);
    assert_eq!(report["timer_sites"].items().len(), 30);
    let lines = markdown(&obj! {"wakeups" => vec![report]}).join("\n");
    assert!(lines.contains("10 more in report.json"), "{lines}");
}

#[test]
fn no_cpu_file_means_unknown_overhead() {
    let wake = obj! {"component"=>"wm","pid"=>7};
    let result = self_cost(&[], &[wake], 1.);
    assert!(result[0]["cpu_drain_cpu_percent"].is_null());
    assert!(result[0]["resource_sampler_cpu_percent"].is_null());
}

#[test]
fn overhead_distinguishes_zero_from_a_reused_pid() {
    let row = |start, ns| obj! {"component"=>"wm","pid"=>7,"process_start_ticks"=>start,"drain_cpu_ns"=>ns};
    let cpu = [row(4, 900), row(5, 0)].map(|data| {
        let stacks = Stacks::locate(&data, &mut Requests::default());
        (data, stacks)
    });
    let result = self_cost(&cpu, &[row(5, 0), row(6, 0)], 1.);
    assert_eq!(result[0]["cpu_drain_cpu_percent"].as_f64(), Some(0.));
    assert!(result[1]["cpu_drain_cpu_percent"].is_null());
}
