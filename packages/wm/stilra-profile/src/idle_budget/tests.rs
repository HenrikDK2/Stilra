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
