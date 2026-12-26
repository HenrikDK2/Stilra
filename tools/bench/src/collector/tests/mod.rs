use super::{Collector, bounded};
use crate::env::base_env;
use crate::fixture_io::Scratch;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

mod diagnostics;
mod failures;

/// The fixture collector: the profile directory above this unit-test binary holds it.
fn fixture() -> PathBuf {
    let name = "bench-fixture-profile-collector";
    let exe = std::env::current_exe().unwrap();
    let mut found = exe.ancestors().skip(1).map(|dir| dir.join(name));
    found
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{name} missing: build stilra-bench's bins"))
}

struct Fixture {
    scratch: Scratch,
    worker: &'static str,
    stop: &'static str,
}

impl Fixture {
    fn new(worker: &'static str, stop: &'static str) -> Self {
        let scratch = Scratch::new("collector-bounded-").unwrap();
        fs::create_dir(scratch.path().join("out")).unwrap();
        Self {
            scratch,
            worker,
            stop,
        }
    }

    fn path(&self) -> &Path {
        self.scratch.path()
    }

    fn start(&self, timeout: Duration, perf: bool) -> Result<Collector, String> {
        let mut env = base_env(self.path());
        env.push(("STILRA_PROFILE_DIAGNOSTICS".into(), None));
        env.push((
            "TEST_BINARY".into(),
            Some(std::env::current_exe().unwrap().display().to_string()),
        ));
        env.push(("COLLECTOR_TEST_WORKER".into(), Some(self.worker.into())));
        env.push(("COLLECTOR_TEST_STOP".into(), Some(self.stop.into())));
        let mut collector = Collector {
            command: fixture(),
            env,
            folder: Default::default(),
            stopped: true,
            stop_args: &["stop", "--no-zip"],
            bounded: None,
        };
        let (bounded, folder) = bounded::start(
            &collector,
            self.path(),
            perf,
            bounded::Settings {
                timeout,
                out: &self.path().join("out"),
                label: "hidden-workspace",
            },
        )?;
        collector.folder = folder;
        collector.bounded = Some(bounded);
        collector.stopped = false;
        Ok(collector)
    }

    fn stopped(&self, name: &str) {
        let pid = fs::read_to_string(self.path().join(name)).unwrap();
        let text = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        assert!(
            match text {
                Err(_) => true,
                Ok(text) => matches!(
                    text.rsplit_once(") ").unwrap().1.chars().next(),
                    Some('Z' | 'X')
                ),
            },
            "{name} remains live"
        );
    }

    fn retained(&self) {
        let path = self
            .path()
            .join("out/hidden-workspace.collector-failure/fixture/samples.jsonl");
        assert_eq!(fs::read_to_string(path).unwrap(), "partial\n");
        assert!(
            self.path()
                .join("out/hidden-workspace.collector-error.txt")
                .is_file()
        );
    }
}

#[test]
fn ready_worker_keeps_stdout_open_and_finalizes_within_the_bound() {
    let fixture = Fixture::new("ready", "ready");
    let start = Instant::now();
    let mut collector = fixture.start(Duration::from_secs(2), true).unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(
        fs::read_to_string(fixture.path().join("arguments")).unwrap(),
        "_worker --perf\n"
    );
    assert_eq!(
        fs::read_to_string(fixture.path().join("diagnostics")).unwrap(),
        "1"
    );
    collector.stop().unwrap();
    assert_eq!(
        fs::read_to_string(fixture.path().join("stop-diagnostics")).unwrap(),
        ""
    );
    fixture.stopped("worker.pid");
    fixture.stopped("stop.pid");
    assert!(collector.folder.join("samples.jsonl").is_file());
    assert!(
        !fixture
            .path()
            .join("out/hidden-workspace.collector-error.txt")
            .exists()
    );
}

#[test]
fn dropping_a_bounded_collector_uses_bounded_finalization() {
    let fixture = Fixture::new("ready", "ready");
    let collector = fixture.start(Duration::from_secs(2), false).unwrap();
    assert_eq!(
        fs::read_to_string(fixture.path().join("arguments")).unwrap(),
        "_worker --no-perf\n"
    );
    drop(collector);
    fixture.stopped("worker.pid");
    assert!(fixture.path().join("stopped").is_file());
}

/// A fixture subprocess creates a different process group, as the real perf helper does.
#[test]
fn helper_fixture() {
    if std::env::var_os("STILRA_BENCH_COLLECTOR_OWNER").is_none() {
        return;
    }
    let home = std::env::var_os("HOME").unwrap();
    let mut child = Command::new("sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    fs::write(
        Path::new(&home).join("detached.pid"),
        child.id().to_string(),
    )
    .unwrap();
    std::thread::sleep(Duration::from_secs(30));
    child.wait().unwrap();
}
