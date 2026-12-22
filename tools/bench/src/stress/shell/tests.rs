use super::super::Kind;
use super::{Frame, launch::Maps};

#[test]
fn grace_tracks_the_child_and_client_serial_not_a_previous_map() {
    let mut maps = Maps::default();
    let prefix = "wall=1 mono_ns=7 pid=53 level=Info component=wm";
    let connect = |serial, pid| {
        format!(
            r#"{prefix} category=client client=InnerClientId {{ id: 2, serial: {serial} }} peer_pid=Some({pid}) exe="/usr/bin/stilra-files" msg=client connected"#
        )
    };
    let shown = |serial, role| {
        format!(
            r#"{prefix} category=surface surface=4 client=Some(InnerClientId {{ id: 2, serial: {serial} }}) role="toplevel" app_id=Some("{role}") namespace="" msg=first map"#
        )
    };
    maps.observe(53, &connect(1, 111));
    maps.observe(53, &connect(2, 112));
    assert!(matches!(
        maps.observe(53, &shown(1, "files")),
        Some(Frame::Mapped(111, Kind::Files))
    ));
    assert!(maps.observe(53, &shown(2, "firefox")).is_none());
    assert!(maps.observe(99, &shown(2, "files")).is_none());
    assert!(maps.observe(53, &shown(3, "files")).is_none());
    assert!(matches!(
        maps.observe(53, &shown(2, "files")),
        Some(Frame::Mapped(112, Kind::Files))
    ));
}

#[test]
fn grace_rejects_late_previous_child_or_wrong_application() {
    let (sender, stream) = std::sync::mpsc::channel();
    let mut panel = super::Panel {
        stream,
        rail: super::Rail::default(),
        log: super::Tail::default(),
    };
    for frame in [
        Frame::Mapped(111, Kind::Files),
        Frame::Mapped(112, Kind::Terminal),
        Frame::Rail(super::Rail {
            windows: 12,
            ..Default::default()
        }),
        Frame::Mapped(112, Kind::Files),
        Frame::Workspace(3),
    ] {
        sender.send(frame).unwrap();
    }
    super::pace(Some(&mut panel), 112, Kind::Files);
    assert_eq!(panel.rail.windows, 12);
    assert!(matches!(panel.stream.try_recv(), Ok(Frame::Workspace(3))));
}

/// The next window must not map before a cold app that needs longer than the grace period.
#[test]
fn a_slow_app_is_awaited() {
    let (sender, stream) = std::sync::mpsc::channel();
    let mut panel = super::Panel {
        stream,
        rail: super::Rail::default(),
        log: super::Tail::default(),
    };
    let app = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        sender.send(Frame::Mapped(112, Kind::Terminal)).unwrap();
        sender
    });
    super::pace(Some(&mut panel), 112, Kind::Terminal);
    assert!(panel.stream.try_recv().is_err(), "the app's frame was read");
    let _sender = app.join().unwrap();
    assert!(panel.stream.try_recv().is_err(), "nothing else arrived");
}

#[test]
fn a_missing_frame_is_explained_by_the_newest_log_lines() {
    let (_sender, stream) = std::sync::mpsc::channel();
    let log = super::Tail::default();
    for line in 0..20 {
        log.push(format!("line {line}"));
    }
    let panel = super::Panel {
        stream,
        rail: super::Rail::default(),
        log,
    };
    let text = panel.log.explain("no frame".into());
    assert!(
        text.starts_with("no frame\nlast log lines:\n  line 8\n"),
        "{text}"
    );
    assert!(text.ends_with("  line 19"), "{text}");
}
