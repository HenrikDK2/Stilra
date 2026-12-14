use super::streams::{LogReader, Streams, TAIL_BYTES};
use super::{Session, startup};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Directory(PathBuf);

impl Directory {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "bench-startup-test-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn session(&self, mode: &str) -> Result<Session, String> {
        // Parallel child spawning can inherit writable fixture fds before exec closes them.
        // Execute an unchanged source fixture so no test holds its executable open for writing.
        let wm = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/session-wm.sh");
        Session::start_with(
            &self.0,
            &wm,
            &[],
            &[("STILRA_BENCH_TEST_WM_MODE", Some(mode))],
            None,
        )
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    child: Child,
    streams: Option<Streams>,
    _directory: Directory,
}

impl Fixture {
    fn new(script: &str) -> Self {
        let directory = Directory::new();
        let (streams, [_, stdout, stderr]) = Streams::new(&directory.0).unwrap();
        let child = Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(stdout)
            .stderr(stderr)
            .process_group(0)
            .spawn()
            .unwrap();
        Self {
            child,
            streams: Some(streams),
            _directory: directory,
        }
    }

    fn wait(&mut self, timeout: Duration) -> Result<(), String> {
        startup::handshake(&mut self.child, self.streams.as_mut().unwrap(), timeout)
    }

    fn log(&mut self) -> LogReader {
        self.streams.take().unwrap().finish().unwrap().1
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", self.child.id())])
            .stderr(Stdio::null())
            .status();
        let _ = self.child.wait();
    }
}

#[test]
fn runtime_is_private_with_standard_umask() {
    const MARKER: &str = "STILRA_BENCH_TEST_UMASK_CHILD";
    if std::env::var_os(MARKER).is_none() {
        let output = Command::new("sh")
            .args(["-c", "umask 022; exec \"$@\"", "bench-umask"])
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "session::tests::runtime_is_private_with_standard_umask",
                "--nocapture",
            ])
            .env(MARKER, "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "stdout={}\nstderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let directory = Directory::new();
    let session = directory.session("ready").unwrap();
    assert_eq!(
        fs::metadata(&session.path).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let path = session.path.clone();
    drop(session);
    assert!(!path.exists());
}

#[test]
fn early_exit_reports_stderr_and_exit_status() {
    let directory = Directory::new();
    let error = directory.session("early-exit").err().unwrap();
    assert!(error.contains("EOF waiting for \"wm-test\""), "{error}");
    assert!(error.contains("exit status: 23"), "{error}");
    assert!(error.contains("fatal: fixture startup failed"), "{error}");
}

#[test]
fn signal_exit_reports_the_signal() {
    let mut fixture = Fixture::new("printf 'terminated during startup\\n' >&2; kill -TERM $$");
    let error = fixture.wait(Duration::from_secs(2)).unwrap_err();
    assert!(error.contains("signal: 15"), "{error}");
    assert!(error.contains("terminated during startup"), "{error}");
}

#[test]
fn noisy_startup_replays_all_stderr_then_the_live_stream() {
    let mut fixture = Fixture::new(concat!(
        "printf 'first startup event\\n' >&2; ",
        "dd if=/dev/zero bs=1024 count=1024 >&2 2>/dev/null; ",
        "printf 'last startup event\\n' >&2; printf 'wm-test\\n'; ",
        "IFS= read -r reply; printf 'live event: %s\\n' \"$reply\" >&2"
    ));
    fixture.wait(Duration::from_secs(3)).unwrap();
    let mut log = fixture.log();
    let mut expected = b"first startup event\n".to_vec();
    expected.resize(expected.len() + 1024 * 1024, 0);
    expected.extend_from_slice(b"last startup event\n");
    let mut prefix = vec![0; expected.len()];
    log.read_exact(&mut prefix).unwrap();
    assert_eq!(prefix, expected);
    fixture
        .child
        .stdin
        .take()
        .unwrap()
        .write_all(b"continue\n")
        .unwrap();
    let mut live = String::new();
    log.read_to_string(&mut live).unwrap();
    assert_eq!(live, "live event: continue\n");
}

#[test]
fn failure_stderr_is_a_bounded_lossy_tail() {
    let mut fixture = Fixture::new(concat!(
        "printf 'discarded startup prefix\\n' >&2; ",
        "dd if=/dev/zero bs=1024 count=256 >&2 2>/dev/null; ",
        "printf '\\377final startup failure\\n' >&2; exit 29"
    ));
    let error = fixture.wait(Duration::from_secs(2)).unwrap_err();
    assert!(error.contains("exit status: 29"), "{error}");
    assert!(error.ends_with("�final startup failure\n"));
    assert!(!error.contains("discarded startup prefix"));
    assert!(error.len() < TAIL_BYTES + 512);
}

#[test]
fn closed_stdout_does_not_wait_for_a_live_child_or_stderr_eof() {
    let mut fixture = Fixture::new("printf 'stdout closed\\n' >&2; exec 1>&-; read -r hold");
    let started = Instant::now();
    let error = fixture.wait(Duration::from_secs(5)).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(error.contains("EOF waiting"), "{error}");
    assert!(error.contains("wm still running"), "{error}");
    assert!(error.contains("stdout closed"), "{error}");
    assert!(fixture.child.try_wait().unwrap().is_none());
}

#[test]
fn wrong_ready_line_from_a_live_child_is_reported_without_waiting() {
    let mut fixture = Fixture::new("printf 'wrong wm-test\\n'; read -r hold");
    let started = Instant::now();
    let error = fixture.wait(Duration::from_secs(5)).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(error.contains("unexpected wm startup line"), "{error}");
    assert!(error.contains("wrong wm-test"), "{error}");
    assert!(error.contains("wm still running"), "{error}");
}

#[test]
fn a_live_child_without_readiness_obeys_the_deadline() {
    let mut fixture =
        Fixture::new("printf 'still starting'; printf 'waiting\\n' >&2; read -r hold");
    let started = Instant::now();
    let error = fixture.wait(Duration::from_millis(100)).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(error.contains("timed out waiting"), "{error}");
    assert!(error.contains("still starting"), "{error}");
    assert!(error.contains("waiting"), "{error}");
    assert!(fixture.child.try_wait().unwrap().is_none());
}

#[test]
fn inherited_streams_do_not_hide_an_exited_child() {
    let mut fixture = Fixture::new("sleep 30 & printf 'parent failed\\n' >&2; exit 31");
    let started = Instant::now();
    let error = fixture.wait(Duration::from_secs(5)).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(error.contains("exit status: 31"), "{error}");
    assert!(error.contains("parent failed"), "{error}");
}
