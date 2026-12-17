//! Actual Cargo freshness after isolated execution of the cloud setup script; no Nix or network.

#[path = "../../launch/tests/launch_case/mod.rs"]
mod launch_case;

use launch_case::{LaunchCase, mtime_ns};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use stilra_tool_common::json::Json;

const FIRST_DATE: i64 = 946_684_800;
const DAY: i64 = 86_400;
const OLD: &str = "fn main() { println!(\"OLD\"); }\n";
const NEW: &str = "fn main() { println!(\"NEW\"); }\n";

struct SetupCase {
    case: LaunchCase,
    env: Vec<(String, String)>,
    main: PathBuf,
    stamp: PathBuf,
    first_head: String,
}

impl SetupCase {
    fn new() -> Self {
        let case = LaunchCase::new("stilra-cloud-setup-");
        let mut env: Vec<(String, String)> = std::env::vars()
            .filter(|(name, _)| {
                !matches!(
                    name.as_str(),
                    "CARGO_TARGET_DIR"
                        | "CARGO_BUILD_TARGET_DIR"
                        | "CARGO_BUILD_BUILD_DIR"
                        | "WM_COLD_TARGET"
                        | "RUSTC_WRAPPER"
                        | "RUSTC_WORKSPACE_WRAPPER"
                        | "RUSTFLAGS"
                        | "CARGO_ENCODED_RUSTFLAGS"
                        | "GIT_AUTHOR_DATE"
                        | "GIT_COMMITTER_DATE"
                        | "PATH"
                )
            })
            .collect();
        let path = std::env::var("PATH").unwrap();
        for (name, value) in [
            ("GIT_AUTHOR_NAME", "Stilra setup fixture".to_string()),
            ("GIT_AUTHOR_EMAIL", "fixture@example.invalid".into()),
            ("GIT_COMMITTER_NAME", "Stilra setup fixture".into()),
            ("GIT_COMMITTER_EMAIL", "fixture@example.invalid".into()),
            (
                "CLOUD_SETUP_TEST_LOG",
                case.path(".target/fixture-phases.log")
                    .display()
                    .to_string(),
            ),
            (
                "STILRA_DEV_BIN",
                env!("CARGO_BIN_EXE_stilra-dev").to_string(),
            ),
            ("PATH", format!("{}:{path}", case.path("bin").display())),
        ] {
            env.push((name.into(), value));
        }
        case.write(
            "Cargo.toml",
            "[package]\nname = \"mtime-probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [profile.dev]\ndebug = \"line-tables-only\"\ncodegen-units = 32\n",
        );
        case.write(
            ".cargo/config.toml",
            "[build]\ntarget-dir = \".target\"\nrustflags = [\"-C\", \"force-frame-pointers=yes\"]\n",
        );
        case.write(".gitignore", ".target/\n");
        let main = case.write("src/main.rs", OLD);
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        for relative in [
            "bin/nix",
            "tools/scripts/dev/dev",
            "tools/scripts/dev/cloud-nix-prep",
        ] {
            let target = case.write(relative, "");
            fs::copy(env!("CARGO_BIN_EXE_dev-fixture-phase"), &target).unwrap();
            fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        }
        for name in ["cloud-setup", "stilra-dev"] {
            let target = case.path("tools/scripts/dev").join(name);
            fs::copy(here.join("../scripts/dev").join(name), target).unwrap();
        }
        let stamp = case.path(".target/dev-env/mtimes.stamp");
        let mut this = Self {
            case,
            env,
            main,
            stamp,
            first_head: String::new(),
        };
        this.git(&["init", "-q", "--initial-branch=main"], &[]);
        this.command(&["cargo", "generate-lockfile", "--offline"], &[]);
        this.first_head = this.commit("initial OLD", FIRST_DATE);
        this.assert_build("OLD", false);
        this
    }

    fn command(&self, args: &[&str], extra: &[(&str, String)]) -> Output {
        let mut command = Command::new(args[0]);
        command
            .args(&args[1..])
            .current_dir(self.case.root.path())
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .envs(extra.iter().map(|(k, v)| (k, v)));
        let out = self.case.run(
            command,
            std::time::Duration::from_secs(30),
            "command timed out",
        );
        assert!(
            out.status.success(),
            "{args:?}\n{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }

    fn git(&self, args: &[&str], extra: &[(&str, String)]) -> String {
        let mut full = vec!["git", "-c", "core.hooksPath=/dev/null"];
        full.extend_from_slice(args);
        let out = self.command(&full, extra);
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(&self, message: &str, date: i64) -> String {
        let stamp = format!("@{date} +0000");
        let extra = [
            ("GIT_AUTHOR_DATE", stamp.clone()),
            ("GIT_COMMITTER_DATE", stamp),
        ];
        self.git(&["add", "."], &[]);
        self.git(&["commit", "-qm", message], &extra);
        self.git(&["rev-parse", "HEAD"], &[])
    }

    fn change_source(&self, date: i64) {
        fs::write(&self.main, NEW).unwrap();
        let second = self.commit("changed NEW", date);
        assert_ne!(second, self.first_head);
        assert_eq!(self.git(&["status", "--porcelain"], &[]), "");
        let references = build_stamps(&self.case.path(".target"));
        assert!(!references.is_empty());
        let reference = references.iter().map(|p| mtime_ns(p)).max().unwrap();
        assert!(mtime_ns(&self.main) > reference);
        assert!(i128::from(date) * 1_000_000_000 < reference);
    }

    fn run_setup(&self) {
        let setup = self.case.path("tools/scripts/dev/cloud-setup");
        self.command(&["bash", setup.to_str().unwrap()], &[]);
        let log = fs::read_to_string(self.case.path(".target/fixture-phases.log")).unwrap();
        let count = |prefix: &str| log.lines().filter(|l| l.starts_with(prefix)).count();
        assert_eq!(count("dev "), 7);
        assert_eq!(count("cloud-nix-prep"), 2);
    }

    fn assert_build(&self, expected: &str, fresh: bool) {
        let result = self.command(
            &[
                "cargo",
                "build",
                "--offline",
                "--locked",
                "--message-format=json",
            ],
            &[],
        );
        let stdout = String::from_utf8_lossy(&result.stdout);
        let artifacts: Vec<Json> = stdout
            .lines()
            .map(|line| Json::parse(line).unwrap())
            .filter(|r| r.get("reason").as_str() == Some("compiler-artifact"))
            .collect();
        assert_eq!(artifacts.len(), 1);
        let probe = self.case.path(".target/debug/mtime-probe");
        let output = self.command(&[probe.to_str().unwrap()], &[]);
        let output = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let actual = artifacts[0].get("fresh").as_bool();
        assert_eq!(
            output,
            expected,
            "Cargo fresh={actual:?}; {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(actual, Some(fresh));
    }

    fn check_clean_commit(&self, date: i64) {
        self.change_source(date);
        let before = mtime_ns(&self.main);
        self.run_setup();
        self.assert_build("NEW", false);
        assert_eq!(mtime_ns(&self.main), before);
        assert!(!self.stamp.exists());
    }
}

#[test]
fn same_second_commit_dates_cannot_hide_new_source() {
    SetupCase::new().check_clean_commit(FIRST_DATE);
}

#[test]
fn later_commit_older_than_cached_build_cannot_hide_new_source() {
    SetupCase::new().check_clean_commit(FIRST_DATE + DAY);
}

#[test]
fn existing_marker_is_left_unchanged() {
    let case = SetupCase::new();
    case.case.write(
        ".target/dev-env/mtimes.stamp",
        &format!("{}\n", case.first_head),
    );
    let marker = (fs::read(&case.stamp).unwrap(), mtime_ns(&case.stamp));
    case.change_source(FIRST_DATE + DAY);
    let before = mtime_ns(&case.main);
    case.run_setup();
    case.assert_build("NEW", false);
    assert_eq!(mtime_ns(&case.main), before);
    assert_eq!(
        (fs::read(&case.stamp).unwrap(), mtime_ns(&case.stamp)),
        marker
    );
}

#[test]
fn dirty_source_keeps_its_timestamp_and_rebuilds() {
    let case = SetupCase::new();
    fs::write(&case.main, NEW).unwrap();
    let before = mtime_ns(&case.main);
    assert_ne!(case.git(&["status", "--porcelain"], &[]), "");
    case.run_setup();
    case.assert_build("NEW", false);
    assert_eq!(mtime_ns(&case.main), before);
    assert!(!case.stamp.exists());
}

#[test]
fn unchanged_warm_artifact_stays_fresh() {
    let case = SetupCase::new();
    case.run_setup();
    case.assert_build("OLD", true);
}

/// Cargo's per-unit build stamps: `.fingerprint/*/invoked.timestamp`, or
/// `build/*/*/fingerprint/*.timestamp` in the nightly build-dir layout.
fn build_stamps(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(build_stamps(&path));
        } else if path.extension().is_some_and(|e| e == "timestamp") {
            found.push(path);
        }
    }
    found
}
