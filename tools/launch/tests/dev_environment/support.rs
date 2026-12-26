//! Isolated file trees and subprocesses for the checked-in developer wrapper.

use crate::launch_case::{LaunchCase, Spawned, names_in, which};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use stilra_tool_common::json::Json;

#[path = "support/cancellation.rs"]
mod cancellation;

pub const CWD_COMMAND: [&str; 3] = ["/bin/sh", "-c", "pwd -P"];

/// Options of one wrapper invocation.
#[derive(Default)]
pub struct Run {
    pub mode: String,
    pub script: Option<PathBuf>,
    pub extra: Vec<(String, String)>,
}

impl Run {
    pub fn new() -> Self {
        Self {
            mode: "normal".into(),
            ..Self::default()
        }
    }

    pub fn mode(mut self, mode: &str) -> Self {
        self.mode = mode.into();
        self
    }

    pub fn script(mut self, script: PathBuf) -> Self {
        self.script = Some(script);
        self
    }

    pub fn env(mut self, name: &str, value: impl Into<String>) -> Self {
        self.extra.push((name.into(), value.into()));
        self
    }
}

pub struct EnvironmentCase {
    pub case: LaunchCase,
    pub origin: PathBuf,
    pub directory: PathBuf,
}

impl EnvironmentCase {
    pub fn new() -> Self {
        let case = LaunchCase::new("stilra-dev-env-");
        case.write("flake.nix", "fixture flake\n");
        case.write("flake.lock", "fixture lock\n");
        case.write("tools/scripts/dev/mold-linker", "fixture linker\n");
        case.write("nix/a.nix", "1");
        case.write("nix/b.nix", "23");
        let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/dev");
        for name in ["dev", "shared-cache", "shallow-share"] {
            fs::copy(
                scripts.join(name),
                case.path(&format!("tools/scripts/dev/{name}")),
            )
            .unwrap();
        }
        fs::create_dir(case.path("bin")).unwrap();
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake_nix.sh");
        for name in ["nix", "prep"] {
            symlink(&fake, case.path(&format!("bin/{name}"))).unwrap();
        }
        fs::create_dir(case.path("caller-directory")).unwrap();
        let origin = fs::canonicalize(case.path("caller-directory")).unwrap();
        let directory = case.path(".target/dev-env");
        Self {
            case,
            origin,
            directory,
        }
    }

    pub fn root(&self) -> &Path {
        self.case.root.path()
    }

    pub fn environment(&self, run: &Run) -> BTreeMap<String, String> {
        let mut env: BTreeMap<String, String> = std::env::vars()
            .filter(|(name, _)| {
                !["STILRA_DEV_ENV", "STILRA_DEV_REFRESH", "STILRA_DEV_PREPPED"]
                    .contains(&name.as_str())
            })
            .collect();
        let path = env.get("PATH").cloned().unwrap_or_default();
        let bin = self.case.path("bin");
        env.insert("PATH".into(), format!("{}:{path}", bin.display()));
        env.insert("DEV_TEST_ROOT".into(), self.root().display().to_string());
        env.insert("DEV_TEST_MODE".into(), run.mode.clone());
        env.insert(
            "DEV_TEST_FIXTURE".into(),
            env!("CARGO_BIN_EXE_launch-fixture-nix").into(),
        );
        env.insert(
            "STILRA_NIX_PREP".into(),
            bin.join("prep").display().to_string(),
        );
        env.insert("STILRA_DEV_BIN".into(), stilra_dev().display().to_string());
        env.extend(run.extra.iter().cloned());
        env
    }

    pub fn start(&self, args: &[&str], run: Run) -> Spawned {
        let script = run
            .script
            .clone()
            .unwrap_or_else(|| self.case.path("tools/scripts/dev/dev"));
        let mut command = Command::new(script);
        command
            .args(args)
            .current_dir(&self.origin)
            .env_clear()
            .envs(self.environment(&run));
        self.case.spawn(command)
    }

    pub fn finish(&self, child: Spawned, timeout: u64) -> Output {
        self.case.finish(
            child,
            Duration::from_secs(timeout),
            "developer wrapper retained a lock or failed to stop its child",
        )
    }

    pub fn invoke(&self, args: &[&str], run: Run) -> Output {
        self.finish(self.start(args, run), 5)
    }

    pub fn success(&self, args: &[&str], run: Run) -> String {
        let out = self.invoke(args, run);
        assert_eq!(
            out.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    pub fn count(&self, action: &str) -> usize {
        self.case
            .events()
            .iter()
            .filter(|item| item.get("action").as_str() == Some(action))
            .count()
    }

    pub fn events(&self) -> Vec<Json> {
        self.case.events()
    }

    pub fn await_event(&self, action: &str) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if self.count(action) > 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("fixture did not reach {action}");
    }

    pub fn published(&self) -> Vec<String> {
        names_in(&self.directory, |name| name.ends_with(".sh"))
    }

    pub fn assert_no_attempt_files(&self) {
        assert!(self.attempt_files().is_empty());
    }

    fn attempt_files(&self) -> Vec<String> {
        names_in(&self.directory, |name| {
            name.starts_with(".new.") || name.starts_with(".log.")
        })
    }
}

pub fn host_tool(name: &str) -> PathBuf {
    which(name)
}

/// Use one build for the nextest run, including its individually spawned test processes.
pub fn stilra_dev() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let run = std::env::var("NEXTEST_RUN_ID").ok().filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        });
        if let Some(run) = run {
            let directory = workspace.join(".target/launcher-test-builds").join(run);
            return build_once(&directory, || build_dev(&workspace));
        }
        build_dev(&workspace)
    })
}

fn build_once(directory: &Path, build: impl FnOnce() -> PathBuf) -> PathBuf {
    fs::create_dir_all(directory).expect("fixture build directory");
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(directory.join("lock"))
        .expect("fixture build lock");
    lock.lock().expect("lock fixture build");
    let record = directory.join("binary");
    if let Ok(path) = fs::read_to_string(&record) {
        let path = PathBuf::from(path);
        if path.is_file() {
            return path;
        }
    }

    let executable = build();
    stilra_tool_common::persist::write(
        &record,
        executable.to_str().expect("UTF-8 build output").as_bytes(),
    )
    .expect("record fixture build");
    executable
}

fn build_dev(workspace: &Path) -> PathBuf {
    let output = Command::new(env!("CARGO"))
        .args(["build", "--quiet", "--locked", "-p", "stilra-dev"])
        .arg("--message-format=json")
        .current_dir(workspace)
        .stderr(Stdio::inherit())
        .output()
        .expect("cargo build -p stilra-dev");
    assert!(output.status.success(), "cargo build -p stilra-dev failed");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| Json::parse(line).ok())
        .filter(|message| message.get("target").get("name").as_str() == Some("stilra-dev"))
        .find_map(|message| message.get("executable").as_str().map(PathBuf::from))
        .expect("stilra-dev executable")
}

#[test]
fn separate_fixture_clients_share_one_rust_build() {
    let temp = stilra_tool_common::testing::TempDir::new("launch-build-once");
    let exe = temp.write("built", "fixture binary");
    let record = temp.join("record");
    assert_eq!(build_once(&record, || exe.clone()), exe);
    assert_eq!(build_once(&record, || panic!("duplicate build")), exe);
    fs::remove_file(&exe).unwrap();
    assert_eq!(build_once(&record, || temp.write("built", "repaired")), exe);
}
