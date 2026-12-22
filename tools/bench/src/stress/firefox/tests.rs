use super::*;
use crate::common::json::Json;

const CROSSINGS: &str = r#"[
    {"name":"pointer-motion","ph":"i","ts":1100},
    {"name":"pointer-dispatch","ph":"X","ts":1110,"dur":10,"args":{"arg0":1,"arg1":1}},
    {"name":"focus-change","ph":"i","ts":1150,"args":{"arg0":110,"arg1":129,"arg2":2}},
    {"name":"pointer-motion","ph":"i","ts":2100},
    {"name":"pointer-dispatch","ph":"X","ts":2110,"dur":10,"args":{"arg0":2,"arg1":1}},
    {"name":"focus-change","ph":"i","ts":2150,"args":{"arg0":129,"arg1":110,"arg2":2}}
]"#;

#[test]
fn reversals_between_unrelated_windows_do_not_count_as_the_named_pair() {
    let events = Json::parse(&CROSSINGS.replace("129", "77")).unwrap();
    let result = evidence::observe(&phase(), events.items(), &pair(&scene(), 0).unwrap());
    assert!(result.latency_ms.is_empty());
}

fn phase() -> Phase {
    Phase {
        name: CROSS,
        window: 950_000..3_000_000,
        sent: vec![1_000_000, 2_000_000],
        lags: vec![0.2, 0.2],
        cpu_ns: Some(200_000),
        peers: Vec::new(),
        pss_kib: None,
    }
}

fn scene() -> Scene {
    let tile = |x| scene::Window {
        workspace: 1,
        rect: [x, 0, 500, 300],
        floating: false,
        fullscreen: false,
    };
    Scene {
        workspace: 1,
        focus: 110,
        windows: [(110, tile(0)), (129, tile(500))].into(),
        visible: [("firefox", (110, 7)), (MANAGER, (129, 9))].into(),
        ..Scene::default()
    }
}

#[test]
fn same_distance_controls_are_mirrored_for_either_tile_order() {
    let mut scene = scene();
    let left = pair(&scene, 0).unwrap();
    assert_eq!(
        (left.browser_x, left.manager_x, left.control_x),
        (476, 524, 428)
    );
    scene.windows.get_mut(&110).unwrap().rect[0] = 500;
    scene.windows.get_mut(&129).unwrap().rect[0] = 0;
    let right = pair(&scene, 0).unwrap();
    assert_eq!(
        (right.browser_x, right.manager_x, right.control_x),
        (524, 476, 572)
    );
}

#[test]
fn scaled_default_gutter_preserves_the_control_distance_in_both_orders() {
    // Settled 5120x1440 scene at scale 1.15, with Task Manager on the left.
    let tile = |x, w| scene::Window {
        workspace: 1,
        rect: [x, 14, w, 1412],
        floating: false,
        fullscreen: false,
    };
    let mut scene = Scene {
        workspace: 1,
        focus: 8,
        windows: [(2, tile(1353, 2496)), (8, tile(3858, 1248))].into(),
        visible: [("firefox", (8, 3)), (MANAGER, (2, 1278))].into(),
        ..Scene::default()
    };
    let defaults = scene::defaults().unwrap();
    let gap = inner_gap(defaults, "1.15").unwrap();
    assert_eq!(gap, 9);
    assert_eq!(inner_gap(defaults, "1.0"), Some(8));
    assert_eq!(inner_gap(defaults, "1.25"), Some(10));
    assert_eq!(inner_gap(defaults, "1.3333"), Some(11));
    assert_eq!(inner_gap(defaults, "NaN"), None);
    assert_eq!(inner_gap(defaults, "1.152"), None);

    let right = pair(&scene, gap).unwrap();
    assert_eq!(
        (right.browser_x, right.manager_x, right.control_x, right.y),
        (3877, 3829, 3925, 720)
    );
    assert!(pair(&scene, 0).is_none());
    assert!(pair(&scene, 8).is_none());
    assert!(pair(&scene, 10).is_none());
    scene.windows.insert(8, tile(1353, 2496));
    scene.windows.insert(2, tile(3858, 1248));
    let left = pair(&scene, gap).unwrap();
    assert_eq!(
        (left.browser_x, left.manager_x, left.control_x, left.y),
        (3829, 3877, 3781, 720)
    );
    for x in [3848, 3849, 3857, 3859] {
        scene.windows.insert(2, tile(x, 1248));
        assert!(pair(&scene, gap).is_none());
    }
}

#[test]
fn anonymous_tiles_wrong_workspace_or_extra_windows_are_not_the_pair() {
    let mut state = scene();
    state.visible.remove("firefox");
    state.visible.insert("terminal-fixture", (110, 7));
    assert!(pair(&state, 0).is_none());
    state.visible.insert("firefox-esr", (110, 7));
    assert!(pair(&state, 0).is_some());
    state.visible.insert(MANAGER, (110, 9));
    assert!(pair(&state, 0).is_none());
    for corrupt in [
        |s: &mut Scene| s.windows.get_mut(&110).unwrap().floating = true,
        |s: &mut Scene| s.windows.get_mut(&129).unwrap().fullscreen = true,
        |s: &mut Scene| s.windows.get_mut(&129).unwrap().workspace = 2,
        |s: &mut Scene| s.windows.get_mut(&129).unwrap().rect[0] += 60,
        |s: &mut Scene| {
            s.windows.insert(130, s.windows[&110]);
        },
        |s: &mut Scene| s.popup = Some(302),
    ] {
        let mut state = scene();
        corrupt(&mut state);
        assert!(pair(&state, 0).is_none());
    }
}

#[test]
fn switches_need_matching_dispatch_direction_cause_and_roundtrip() {
    let inspect = |text: &str| {
        let events = Json::parse(text).unwrap();
        evidence::observe(&phase(), events.items(), &pair(&scene(), 0).unwrap())
    };
    let correct = inspect(CROSSINGS);
    assert_eq!(correct.latency_ms, [0.15, 0.15]);
    assert_eq!(correct.dispatch_ms, [0.11, 0.11]);
    assert!(correct.complete(2, 2));
    assert!(!correct.complete(2, 0));
    for broken in [
        CROSSINGS.replace("pointer-motion", "other"),
        CROSSINGS.replace("pointer-dispatch", "other"),
        CROSSINGS.replace("\"arg0\":2,", "\"arg0\":3,"),
        CROSSINGS.replace("\"arg2\":2", "\"arg2\":0"),
        CROSSINGS.replace("\"arg2\":2", "\"arg2\":1"),
        CROSSINGS.replace("\"arg0\":129,\"arg1\":110", "\"arg0\":110,\"arg1\":129"),
        CROSSINGS.replace("2150", "2250"),
        CROSSINGS.replace("2110", "2160"),
        CROSSINGS.replace("129", "0"),
        CROSSINGS.replace(']', r#",{"name":"key-dispatch","ph":"X","ts":2800}]"#),
        CROSSINGS.replace(']', r#",{"name":"focus-change","ph":"i","ts":2800}]"#),
    ] {
        assert!(!inspect(&broken).complete(2, 2), "{broken}");
    }
    assert!(inspect(&CROSSINGS.replace("focus-change", "other")).complete(2, 0));
}

#[test]
fn machine_share_excludes_children_and_guest_double_counting() {
    let ticks = |user, total| {
        Ticks::parse(
            &format!("18 (wm (test)) S 1 2 3 4 5 6 7 8 9 10 {user} 5 300 150"),
            &format!("cpu  {total} 2 2 2 2 2 2 2 {total} 2\ncpu0 12"),
        )
        .unwrap()
    };
    let start = ticks(10, 100);
    assert_eq!(ticks(12, 200).since(start), Some(2.));
    assert_eq!(ticks(10, 200).since(start), Some(0.));
    assert_eq!(ticks(9, 200).since(start), None);
    assert_eq!(ticks(12, 100).since(start), None);
    assert_eq!(Ticks::parse("18 (wm) S", "cpu 1 2 3 4 5 6 7 8"), None);
    assert_eq!(
        Ticks::parse("18 (wm) S 1 2 3 4 5 6 7 8 9 10 5 5", "cpu 1 2"),
        None
    );
}

#[test]
fn incomplete_or_foreign_traces_cannot_confirm_crossings() {
    let profile = r#"{"processId":412,"droppedEvents":0,"overwrittenEvents":0,
        "profile":{"lane_exhausted":0,"clock_domain":"linux-clock-monotonic",
        "start_ns":100,"end_ns":3000000}}"#;
    let covered = |text: &str| evidence::trace_covers(&Json::parse(text).unwrap(), &[phase()], 412);
    assert!(covered(profile));
    for broken in [
        profile.replace("412", "13"),
        profile.replace("3000000", "2500000"),
        profile.replace("monotonic", "wall"),
        profile.replace("droppedEvents", "missing"),
        profile.replace("overwrittenEvents\":0", "overwrittenEvents\":2"),
        profile.replace("lane_exhausted\":0", "lane_exhausted\":1"),
    ] {
        assert!(!covered(&broken));
    }
}

#[test]
fn fallback_clients_and_spoofed_app_ids_do_not_match_real_owners() {
    let owners = r#"{"surfaces":[
        {"id":110,"role":"toplevel","app_id":"firefox","pid":235,"exe":"firefox-esr"},
        {"id":129,"role":"toplevel","app_id":"stilra-task-manager","pid":236,"exe":"stilra-task-manager"}
    ]}"#;
    let valid = |text: &str| {
        evidence::owners_match(
            &Json::parse(text).unwrap(),
            &pair(&scene(), 0).unwrap(),
            [235, 236],
        )
    };
    assert!(valid(owners));
    for broken in [
        owners.replace("firefox-esr", "wm-bench"),
        owners.replace("235", "236"),
        owners.replace("toplevel", "popup"),
        owners.replace("129", "123"),
        owners.replace("stilra-task-manager", "files"),
    ] {
        assert!(!valid(&broken));
    }
}

#[test]
fn report_uses_elapsed_time_and_actual_switches_and_does_not_invent_cpu() {
    // Deliberately slower than the target. Each consecutive pair contains the
    // requested reversal. The duplicate fixture shifts both trace and input.
    let mut trial = phase();
    trial.sent.clear();
    trial.lags.clear();
    trial.cpu_ns = Some(MOVES as u64 * 2_000_000);
    trial.window = 0..(MOVES as i64 * 50_000_000);
    let mut trace = Vec::new();
    for index in 0..MOVES {
        let start = 1 + index * 50;
        trial.sent.push(start as u64 * 1_000_000);
        trial.lags.push(0.2);
        let (from, to) = if index.is_multiple_of(2) {
            (110, 129)
        } else {
            (129, 110)
        };
        let us = start * 1000;
        let events = format!(
            r#"[
            {{"name":"pointer-motion","ph":"i","ts":{us}}},
            {{"name":"pointer-dispatch","ph":"X","ts":{},"dur":10,"args":{{"arg0":{start},"arg1":1}}}},
            {{"name":"focus-change","ph":"i","ts":{},"args":{{"arg0":{from},"arg1":{to},"arg2":2}}}}
        ]"#,
            us + 10,
            us + 80
        );
        trace.extend_from_slice(Json::parse(&events).unwrap().items());
    }
    let report = |events: &[Json]| {
        let mut rows = Vec::new();
        let valid = evidence::summary(
            &mut rows,
            std::slice::from_ref(&trial),
            &[None],
            events,
            &pair(&scene(), 0).unwrap(),
        );
        (valid, rows.join("\n"))
    };
    let (valid, text) = report(&trace);
    assert!(valid);
    assert!(text.contains("| crossing | - | 32 | 20.00 | 50.00 |"));
    assert!(text.contains("per exact switch: 2.000"));
    let (valid, text) = report(&trace[..trace.len() - 3]);
    assert!(!valid);
    assert!(text.contains("per exact switch: 2.065"));
    assert!(report(&[]).1.contains("per exact switch: -"));
}

#[test]
fn stalled_replay_cannot_leave_an_old_success_report() {
    let scratch = crate::fixture_io::Scratch::new("firefox-stage").unwrap();
    let path = scratch.path().join("firefox-focus.md");
    fs::write(&path, "Exact pair and pointer transitions confirmed.").unwrap();
    progress(&path, "launch and map").unwrap();
    progress(&path, CROSS).unwrap();
    let pending = fs::read_to_string(path).unwrap();
    assert!(pending.contains("INCOMPLETE"));
    assert!(pending.contains("crossing"));
    assert!(!pending.contains("confirmed"));
}
