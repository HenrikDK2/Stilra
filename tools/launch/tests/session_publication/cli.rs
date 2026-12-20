//! Exercise the actual session CLI publication under a bounded fixture supervisor.
//!
//! Rust denies `unsafe`, so the supervisor cannot become a subreaper (`prctl`); detached
//! children are judged by `/proc` state instead: a zombie counts as exited, and cleanup kills
//! the recorded pid.

use crate::launch_case::LaunchCase;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use stilra_tool_common::json::Json;

struct SessionFixture {
    case: LaunchCase,
    runtime: PathBuf,
    state: PathBuf,
    fail_state: bool,
}

/// `Some(true)` while the process runs, `Some(false)` as a zombie, `None` once it is gone.
fn process_state(pid: u32) -> Option<bool> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .next()?
        .to_string();
    Some(!matches!(fields.as_str(), "Z" | "X"))
}

fn start_token(pid: u32) -> String {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    stat.rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .nth(19)
        .unwrap()
        .to_string()
}

impl SessionFixture {
    fn new(fail_state: bool) -> Self {
        let case = LaunchCase::new("stilra-publication-cli-");
        let root = case.root.path().to_path_buf();
        fs::create_dir(root.join(".git")).unwrap();
        let runtime = root.join("runtime");
        let state = runtime.join("process.json");
        case.write(
            "tools/fixtures/standard-config",
            "wallpaper = \"{wallpaper}\"\n",
        );
        case.write("tools/fixtures/wallpaper.png", "");
        let profile = root.join("target/bench-fast");
        fs::create_dir_all(&profile).unwrap();
        let wm = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/session_publication/wm.sh");
        symlink(wm, profile.join("stilra-wm")).unwrap();
        Self {
            case,
            runtime,
            state,
            fail_state,
        }
    }

    fn pid_file(&self) -> PathBuf {
        self.case.path("wm.pid")
    }

    fn pid(&self) -> u32 {
        fs::read_to_string(self.pid_file())
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    fn invoke(&self, command: &str) -> Output {
        let mut launcher = Command::new(env!("CARGO_BIN_EXE_stilra-launch"));
        launcher
            .args(["session", command])
            .current_dir(self.case.root.path())
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("CARGO_TARGET_DIR", self.case.path("target"))
            .env("WM_SESSION_DIR", &self.runtime)
            .env("SESSION_PUBLICATION_PID_FILE", self.pid_file())
            .env(
                "SESSION_PUBLICATION_FAIL_STATE",
                if self.fail_state { "1" } else { "0" },
            );
        if command == "run" {
            launcher.args([
                "sh",
                "-ec",
                r#""$0" session stop && "$0" session start"#,
                env!("CARGO_BIN_EXE_stilra-launch"),
            ]);
        }
        self.case.run(
            launcher,
            Duration::from_secs(2),
            &format!("session {command} timed out"),
        )
    }

    fn publication_failure(&self) {
        assert!(!self.state.exists());
        let out = self.invoke("start");
        let error = String::from_utf8_lossy(&out.stderr);
        let pid = self.pid();
        assert!(!out.status.success());
        assert!(
            error.contains(&format!("session state {}:", self.state.display())),
            "{error}"
        );
        assert!(!error.contains("remove stale session state"), "{error}");
        assert!(self.state.is_dir());
        // Check before supervisor cleanup: startup itself must kill and reap it.
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "publication left process {pid} behind"
        );
    }

    fn start_stop(&self) {
        let out = self.invoke("start");
        let (stdout, error) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert!(out.status.success(), "{error}");
        assert!(stdout.contains("WAYLAND_DISPLAY=wm-session"), "{stdout}");
        let pid = self.pid();
        let recorded = Json::parse(&fs::read_to_string(&self.state).unwrap()).unwrap();
        assert_eq!(recorded.items().len(), 2);
        assert_eq!(recorded.items()[0].as_f64(), Some(f64::from(pid)));
        assert_eq!(
            recorded.items()[1].as_str(),
            Some(start_token(pid).as_str())
        );
        assert_eq!(
            process_state(pid),
            Some(true),
            "start did not detach a live child"
        );
        let out = self.invoke("stop");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!self.state.exists());
        let deadline = Instant::now() + Duration::from_secs(2);
        while process_state(pid) == Some(true) {
            assert!(
                Instant::now() < deadline,
                "fixture process {pid} did not exit"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for SessionFixture {
    fn drop(&mut self) {
        let Ok(text) = fs::read_to_string(self.pid_file()) else {
            return;
        };
        let Ok(pid) = text.trim().parse::<u32>() else {
            return;
        };
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status();
        let deadline = Instant::now() + Duration::from_secs(2);
        while process_state(pid) == Some(true) {
            if Instant::now() >= deadline {
                assert!(std::thread::panicking(), "fixture children did not exit");
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn publication_failure_after_readiness_reaps_the_owned_child() {
    SessionFixture::new(true).publication_failure();
}

#[test]
fn detached_session_starts_and_stops() {
    SessionFixture::new(false).start_stop();
}

#[test]
fn running_command_can_replace_session_without_cleanup_stopping_it() {
    let fixture = SessionFixture::new(false);
    let out = fixture.invoke("run");
    assert!(out.status.success(), "{out:?}");
    assert!(fixture.state.is_file());
    assert_eq!(process_state(fixture.pid()), Some(true));
    assert!(fixture.invoke("stop").status.success());
}
