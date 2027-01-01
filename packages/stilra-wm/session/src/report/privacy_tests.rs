#![allow(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]

use super::*;
use std::fmt::Write as _;
use std::time::Duration;

#[test]
fn report_modes_export_only_approved_fields() {
    let root = tests::scratch("privacy");
    let logs = root.join("logs");
    let config = root.join("config");
    let recording = root.join("rec");
    fs::create_dir(&recording).unwrap();
    let marker = "unexpected-private-value";
    for name in ["config", "config.managed", "config.local"] {
        fs::write(config.join(name), format!("exec = tool {marker}\n")).unwrap();
    }
    let body = format!(
        "wall=50 mono_ns=0 pid=1 level=Info version=\"{marker}\" commit=\"{marker}\" msg=starting\n\
         wall=60 mono_ns=1 pid=1 level=Warn component={marker} title={marker} msg=stalled\n\
         wall=61 mono_ns=2 pid=1 level=Warn component={marker} title={marker} msg=stalled\n\
         wall=62 mono_ns=3 pid=1 level=Warn msg={marker}\n{marker}\n"
    );
    for name in [
        "wm.log",
        "wm.log.1",
        "stilra-session.log",
        "crash-wm-60-1.log",
    ] {
        fs::write(logs.join(name), &body).unwrap();
    }
    fs::write(logs.join(format!("{marker}.log")), &body).unwrap();
    fs::write(recording.join("wm.log"), &body).unwrap();
    fs::write(recording.join("config"), marker).unwrap();
    fs::write(recording.join("frames.jsonl"), "{}").unwrap();
    let live = format!(
        "renderer: vulkan\nmonitor: {marker} 1920x1080 @ 60.000 Hz, scale 1\n\
         hdr: reference white 203 nits ({marker})\nhdr report (last saved)\n{marker}"
    );
    stilra_log::flight::record("kms", "page_flip", 42, 16, "slow operation");
    stilra_log::flight::record("app", "open", 7, 0, marker);
    let mut leaked = Vec::new();
    for kind in [Kind::Manual, Kind::Crash, Kind::Profile] {
        let path = write(&Request {
            kind,
            home: &root.join("home"),
            logs: &logs,
            config: &config,
            now: UNIX_EPOCH + Duration::from_secs(100),
            stamp: "2026-12-10-14.32",
            live: &live,
            recording: Some(&recording),
        })
        .unwrap();
        let data = fs::read(path).unwrap();
        let archive: String =
            zip::read_all(&data)
                .into_iter()
                .fold(String::new(), |mut out, (name, body)| {
                    let _ = write!(out, "{name}\n{}\n", String::from_utf8_lossy(&body));
                    out
                });
        assert!(archive.contains("renderer: vulkan"));
        assert!(archive.contains("1920x1080"));
        assert!(archive.contains("msg=stalled"));
        assert!(archive.contains("1 identical rows dropped"));
        assert!(archive.contains("dropped_logs="));
        assert!(archive.contains("category=kms op=page_flip id=42 value=16 detail=slow operation"));
        assert!(archive.contains("category=app op=open id=7 value=0 detail=*REDACTED*"));
        assert_eq!(
            archive.contains("recording/frames.jsonl"),
            kind == Kind::Profile
        );
        if archive.contains(marker) {
            leaked.push(kind);
        }
    }
    assert!(leaked.is_empty(), "private data in {leaked:?}");
}

#[test]
fn retain_expected_config_diagnostics_and_native_profile_members() {
    let root = tests::scratch("known-fields");
    let path = root.join("config/config");
    fs::write(
        &path,
        "panel = on\nwallpaper = path\nterminal = private\nanimations = off\n",
    )
    .unwrap();
    let config = export::config(&path).unwrap();
    assert!(config.contains("panel = on"));
    assert!(config.contains("animations = off"));
    assert!(!config.contains("wallpaper") && !config.contains("terminal"));
    let build = r#"version="0.1.0" commit="0123456789abcdef0123456789abcdef01234567""#;
    assert_eq!(
        export::build(build),
        "version=0.1.0 commit=0123456789abcdef0123456789abcdef01234567"
    );
    for name in [
        "wm.trace.json",
        "panel-11.cpu.json",
        ".panel-wrapped-11.cpu.json",
        "report.md",
        "stacks.md",
        "segment.trace.json",
        "wm.wakeups.json",
        "perf.data",
        "capture.json",
    ] {
        assert!(export::attachment(name, false), "{name}");
    }
    assert!(export::attachment("seg-00000001.seg", true));
    assert!(export::attachment("index.json", true));
    assert!(!export::attachment("private.json", false));
    assert!(!export::attachment("wm.log", true));
}

#[test]
fn restart_in_same_second_does_not_contaminate_crash_archive() {
    let root = tests::scratch("same-second");
    let logs = root.join("logs");
    let start = |stamp: &str| {
        format!(
            "wall={stamp} mono_ns=0 pid=1 level=Info component=stilra-session category=startup msg=starting\n"
        )
    };
    fs::write(logs.join("stilra-session.log.1"), start("100.5")).unwrap();
    fs::write(logs.join("stilra-session.log"), start("150.75")).unwrap();
    let row = |stamp: &str, pid: u64| {
        format!("wall={stamp} mono_ns=0 pid={pid} level=Warn component=wm msg=slow\n")
    };
    fs::write(
        logs.join("wm.log"),
        row("100.1", 9) + &row("150.500000001", 10) + &row("150.750", 11),
    )
    .unwrap();
    fs::write(
        logs.join("crash-wm-151000000000-11.log"),
        "crash_at=src/new.rs:5",
    )
    .unwrap();
    let archive = write(&Request {
        kind: Kind::Crash,
        home: &root.join("home"),
        logs: &logs,
        config: &root.join("config"),
        now: UNIX_EPOCH + Duration::from_millis(150600),
        stamp: "same-second",
        live: "",
        recording: None,
    })
    .unwrap();
    let members = zip::read_all(&fs::read(archive).unwrap());
    let wm = members
        .iter()
        .find(|(name, _)| name == "logs/wm.log")
        .unwrap();
    let text = String::from_utf8_lossy(&wm.1);
    assert!(text.contains("pid=10"));
    assert!(!text.contains("pid=9") && !text.contains("pid=11") && !text.contains("dropped"));
    assert!(
        !members
            .iter()
            .any(|(name, _)| name.starts_with("logs/crash-") || name == "logs/stilra-session.log")
    );
}

/// A session started while a crash report settles does not replace the crashed one.
#[test]
fn crash_report_covers_the_session_that_crashed() {
    let root = tests::scratch("crashed-session");
    let logs = root.join("logs");
    fs::create_dir_all(&logs).unwrap();
    let start = |wall: u64, commit: &str| {
        format!(
            "wall={wall}.5 mono_ns=0 pid=1 level=Info component=stilra-session \
                 category=startup version=\"0.1.0\" commit=\"{commit}\" msg=starting\n"
        )
    };

    fs::write(logs.join("stilra-session.log.1"), start(100, "old")).unwrap();
    fs::write(logs.join("stilra-session.log"), start(200, "new")).unwrap();
    fs::write(logs.join("wm.log.1"), start(101, "old")).unwrap();
    fs::write(logs.join("wm.log"), start(201, "new")).unwrap();

    assert_eq!(
        logs::session(&logs, Duration::from_secs(150))
            .start
            .as_secs(),
        100
    );
    assert_eq!(
        logs::session(&logs, Duration::from_secs(250))
            .start
            .as_secs(),
        200
    );
    assert!(logs::build(&logs, Duration::from_secs(150)).contains("\"old\""));
    assert!(logs::build(&logs, Duration::from_secs(250)).contains("\"new\""));
}
