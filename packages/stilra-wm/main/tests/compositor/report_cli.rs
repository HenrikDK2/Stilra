//! `stilra report --crash` and `--profile DIR` (the crash and profiler call sites of the
//! shared writer) without a compositor: a burst of crashes yields one zip with the crash
//! log, a profile adds its recording, and root writes nothing.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

fn zips(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "zip"))
        .collect();
    found.sort();

    found
}

fn open(path: &Path) {
    fs::set_permissions(path, fs::Permissions::from_mode(0o777)).unwrap();
}

/// Burst of three crashes -> exactly one zip holding the wm crash log; then a profile zip.
#[test]
fn crash_burst_makes_one_zip_and_profile_adds_its_recording() {
    // /tmp, not TMPDIR: as root the report runs as an unprivileged user that must reach it.
    let root = Path::new("/tmp").join(format!("stilra-report-cli-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let logs = root.join("logs");
    let recording = root.join("capture-abcdef");
    fs::create_dir_all(&logs).unwrap();
    fs::create_dir_all(&recording).unwrap();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let crash_log = format!("crash-wm-{}-2.log", now.as_nanos());
    fs::write(logs.join(&crash_log), "panicked at profile.rs\n").unwrap();
    fs::write(logs.join("stilra-session.log"), "").unwrap();
    fs::write(recording.join("wm.trace.json"), "{}").unwrap();
    let stilra = root.join("stilra");
    fs::copy(env!("CARGO_BIN_EXE_stilra"), &stilra).unwrap();

    for path in [&root, &logs, &recording, &stilra] {
        open(path);
    }

    for file in [logs.join(&crash_log), logs.join("stilra-session.log")] {
        open(&file);
    }

    open(&recording.join("wm.trace.json"));

    let root_user = Command::new("id").arg("-u").output().unwrap().stdout == b"0\n";
    let can_drop = root_user
        && Command::new("setpriv")
            .args(["--reuid=65534", "--regid=65534", "--clear-groups", "true"])
            .status()
            .is_ok_and(|status| status.success());
    let run = |args: &[&str]| {
        let mut command = if can_drop {
            let mut command = Command::new("setpriv");
            command.args(["--reuid=65534", "--regid=65534", "--clear-groups"]);
            command.arg(&stilra);
            command
        } else {
            Command::new(&stilra)
        };

        command
            .args(args)
            .env("HOME", &root)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("STILRA_LOG_DIR", &logs)
            .env("STILRA_CRASH_SETTLE", "0")
            .env("STILRA_CTL", root.join("no-compositor"))
            .status()
            .unwrap()
    };

    if root_user && !can_drop {
        // Sandboxed root with no unprivileged user: the crash path must refuse to run.
        assert!(run(&["report", "--crash"]).success());
        assert!(zips(&root).is_empty());
        let _ = fs::remove_dir_all(&root);
        return;
    }

    for _ in 0..3 {
        assert!(run(&["report", "--crash"]).success());
    }

    let crash = zips(&root);
    assert_eq!(crash.len(), 1, "{crash:?}");
    // Entry names are stored uncompressed in the zip directory.
    let bytes = fs::read(&crash[0]).unwrap();
    let has = |bytes: &[u8], name: &[u8]| bytes.windows(name.len()).any(|part| part == name);
    assert!(has(&bytes, format!("logs/{crash_log}").as_bytes()));
    assert!(!has(&bytes, b"recording/"));

    assert!(run(&["report", "--profile", recording.to_str().unwrap()]).success());
    let all = zips(&root);
    assert_eq!(all.len(), 2, "{all:?}");
    let profiles = all
        .iter()
        .filter(|path| has(&fs::read(path).unwrap(), b"recording/wm.trace.json"))
        .count();
    assert_eq!(profiles, 1, "{all:?}");
    let _ = fs::remove_dir_all(&root);
}
