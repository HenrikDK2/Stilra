use super::*;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

struct Fixture {
    child: Child,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "stilra-publication-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let child = Command::new(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/session_publication/wm.sh"),
        )
        .env_remove("SESSION_PUBLICATION_MARKER")
        .env_remove("SESSION_PUBLICATION_EXIT_AFTER_READY")
        .env_remove("SESSION_PUBLICATION_PID_FILE")
        .env_remove("SESSION_PUBLICATION_FAIL_STATE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
        Self { child, root }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let deadline = Instant::now() + Duration::from_secs(2);

        while self.child.try_wait().ok().flatten().is_none() {
            if Instant::now() >= deadline {
                assert!(std::thread::panicking(), "publication fixture did not exit");
                break;
            }

            std::thread::sleep(Duration::from_millis(5));
        }

        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn successful_publication_keeps_the_child_and_existing_state_format() {
    let mut fixture = Fixture::new();
    let state = fixture.root.join("process.json");
    let pid = fixture.child.id();
    let token = super::super::start_token(pid).unwrap();
    publish(&mut fixture.child, &state).unwrap();
    assert_eq!(
        fs::read_to_string(state).unwrap(),
        format!("[{pid}, \"{token}\"]")
    );
    assert!(fixture.child.try_wait().unwrap().is_none());
}

#[test]
fn failed_publication_stops_and_reaps_only_the_owned_child() {
    let mut fixture = Fixture::new();
    let mut unrelated = Fixture::new();
    let state = fixture.root.join("process.json");
    fs::create_dir(&state).unwrap();
    let expected_error = fs::write(&state, "").unwrap_err().to_string();
    let started = Instant::now();
    let error = publish(&mut fixture.child, &state).unwrap_err();
    assert!(error.contains(&state.display().to_string()), "{error}");
    assert!(error.contains(&expected_error), "{error}");
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(fixture.child.try_wait().unwrap().is_some());
    assert!(unrelated.child.try_wait().unwrap().is_none());
    assert!(state.is_dir());
}

#[test]
fn publication_reap_deadline_is_bounded() {
    let mut fixture = Fixture::new();
    let started = Instant::now();
    let error = reap_publication_child(&mut fixture.child, started).unwrap_err();
    assert_eq!(
        error,
        format!("timed out reaping process {}", fixture.child.id())
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(fixture.child.try_wait().unwrap().is_none());
}
