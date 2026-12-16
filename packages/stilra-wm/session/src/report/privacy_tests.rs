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
