use super::*;

#[test]
fn frame_windows_keep_every_frame_stable_ties_and_endpoint_fallbacks() {
    let mut frames: Vec<_> = (0..24)
        .map(|frame| {
            obj! {
                "frame" => frame, "output" => "DP-1", "duration_ns" => 10,
                "repaint_wake_ns" => 0, "compose_start_ns" => 100 + frame,
                "presented_ns" => 0, "compose_end_ns" => 200 + frame,
            }
        })
        .collect();
    frames[0].set("duration_ns", 0);
    frames[0].set("stages_ns", obj! { "compose" => 40 });
    frames[1].set("miss_reason", "scanout");
    frames[1].set("stages_ns", obj! { "flip" => 50 });
    let mut owner = Dict::new();
    owner.insert("pid", 7);
    owner.insert("process_start_ticks", 9);
    let windows = frame_windows(&owner, &frames);
    let ids: Vec<_> = windows.iter().map(|row| row["frame_id"].i()).collect();
    assert_eq!(ids, [1, 0].into_iter().chain(2..24).collect::<Vec<_>>());
    assert_eq!(
        windows[0],
        obj! {
            "pid" => 7, "process_start_ticks" => 9, "kind" => "stack-frame-window",
            "frame_id" => 1, "timestamp_ns" => 101, "duration_ns" => 100,
            "args" => obj! { "output" => "DP-1", "cause" => "scanout" },
        }
    );
    assert_eq!(windows[1]["timestamp_ns"], Value::Int(100));
    assert_eq!(windows[1]["args"]["cause"], Value::Null);
}

#[test]
fn frame_windows_skip_missing_or_nonincreasing_endpoints() {
    let frames = [
        obj! { "compose_end_ns" => 20 },
        obj! { "compose_start_ns" => 20 },
        obj! { "compose_start_ns" => 20, "compose_end_ns" => 20 },
        obj! { "compose_start_ns" => 30, "compose_end_ns" => 20 },
    ];
    assert!(frame_windows(&Dict::new(), &frames).is_empty());
}

#[test]
fn mouse_window_is_not_a_keyboard_candidate() {
    let mut events = Analyzer::default();
    for (name, ts, args) in [
        ("pointer-dispatch", 2, obj! {"arg1"=>1,"arg3"=>1000}),
        ("pointer-delivery-surface", 3, obj! {"arg0"=>9,"arg3"=>2000}),
        ("client-commit", 4, obj! {"arg0"=>9}),
    ] {
        events.push(name, obj! {"name"=>name,"ts"=>ts,"args"=>args}.into());
    }

    let frame = obj! {"frame"=>1,"presented_ns"=>6000,"surfaces"=>crate::list![obj!{"surface_id"=>9,"commit_received_ns"=>4000,"commit_applied_ns"=>5000}]};
    let rows = input_windows(&Dict::new(), &events, std::slice::from_ref(&frame));
    assert_eq!(rows[0]["args"]["basis"].s(), "inferred pointer candidate");
    assert_eq!(rows[0]["timestamp_ns"].i(), 1000);
    events.push(
        "key-dispatch",
        obj! {"name"=>"key-dispatch","ts"=>2,"args"=>obj!{"arg2"=>1}}.into(),
    );
    assert!(input_windows(&Dict::new(), &events, &[frame]).is_empty());
}
