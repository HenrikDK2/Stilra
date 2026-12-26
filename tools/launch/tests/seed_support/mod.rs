//! Isolated Git worktrees and real Cargo artifacts for seed regressions.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime};
use stilra_tool_common::testing::TempDir;

pub const PLAIN: &str = "fn main() { println!(\"11\"); }\n";
pub const CHANGED: &str = "fn main() { println!(\"99\"); }\n";

pub struct Fixture {
    pub root: TempDir,
    pub primary: PathBuf,
}

impl Fixture {
    pub fn new(source: &str) -> Self {
        let root = TempDir::new("stilra-seed");
        let primary = root.join("primary");
        let fixture = Self { root, primary };
        write(
            &fixture.primary,
            "Cargo.toml",
            concat!(
                "[workspace]\nmembers = [\"crates/probe\"]\nresolver = \"3\"\n",
                "[profile.dev]\ndebug = 0\nincremental = false\n"
            ),
        );
        write(
            &fixture.primary,
            ".cargo/config.toml",
            "[build]\ntarget-dir = \".target\"\n",
        );
        write(
            &fixture.primary,
            ".gitignore",
            ".target\ncrates/probe/src/payload.txt\n",
        );
        write(
            &fixture.primary,
            "crates/probe/Cargo.toml",
            "[package]\nname = \"seed-probe\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        write(&fixture.primary, "crates/probe/src/main.rs", source);
        checked(command(env!("CARGO"), &fixture.primary).args(["generate-lockfile", "--offline"]));
        fixture.git(&fixture.primary, &["init", "-q", "--initial-branch=main"]);
        fixture.git(&fixture.primary, &["add", "."]);
        fixture.git(&fixture.primary, &["commit", "-qm", "seed fixture"]);

        fixture
    }

    pub fn git(&self, root: &Path, args: &[&str]) -> Vec<u8> {
        checked(
            command("git", root)
                .args([
                    "-c",
                    "core.hooksPath=/dev/null",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "user.name=Seed fixture",
                    "-c",
                    "user.email=seed@example.invalid",
                ])
                .args(args),
        )
        .stdout
    }

    pub fn head(&self, root: &Path) -> Vec<u8> {
        self.git(root, &["rev-parse", "HEAD"])
    }

    pub fn head_time(&self, root: &Path) -> SystemTime {
        let path = self.git(
            root,
            &["rev-parse", "--path-format=absolute", "--git-path", "HEAD"],
        );

        fs::metadata(String::from_utf8(path).unwrap().trim())
            .unwrap()
            .modified()
            .unwrap()
    }

    pub fn worktree(&self, name: &str, head: &[u8]) -> PathBuf {
        let root = self.root.join(name);
        self.git(
            &self.primary,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                name,
                root.to_str().unwrap(),
                std::str::from_utf8(head).unwrap().trim(),
            ],
        );

        root
    }

    pub fn commit_source(&self, root: &Path, source: &str) {
        write(root, "crates/probe/src/main.rs", source);
        self.git(root, &["add", "crates/probe/src/main.rs"]);
        self.git(root, &["commit", "-qm", "change fixture source"]);
    }

    pub fn cargo(&self, root: &Path, action: &str, profile: &str) -> bool {
        let output = checked(command(env!("CARGO"), root).args([
            action,
            "--offline",
            "--locked",
            "--message-format=json",
            "--profile",
            profile,
            "-p",
            "seed-probe",
        ]));
        let text = String::from_utf8(output.stdout).unwrap();
        let artifacts: Vec<&str> = text
            .lines()
            .filter(|line| line.contains("\"reason\":\"compiler-artifact\""))
            .collect();
        assert_eq!(artifacts.len(), 1, "unexpected Cargo output: {text}");

        artifacts[0].contains("\"fresh\":true")
    }

    pub fn seed(&self, root: &Path) {
        let output = checked(command(env!("CARGO_BIN_EXE_stilra-launch"), root).arg("seed-target"));
        assert!(
            output.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    pub fn seed_failure(&self, root: &Path) -> String {
        let output = checked(command(env!("CARGO_BIN_EXE_stilra-launch"), root).arg("seed-target"));
        String::from_utf8(output.stderr).unwrap()
    }

    pub fn seed_locked(&self, root: &Path, lock_path: &Path) {
        let lock = File::open(lock_path).unwrap();
        lock.lock().unwrap();
        let mut child = command(env!("CARGO_BIN_EXE_stilra-launch"), root)
            .arg("seed-target")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        let completed = loop {
            if child.try_wait().unwrap().is_some() {
                break true;
            }
            if Instant::now() >= deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        // Release before reporting a regression so the child cannot outlive the fixture.
        drop(lock);
        let output = child.wait_with_output().unwrap();
        assert!(completed, "seed waited for the held Cargo lock");
        assert!(output.status.success());
        assert!(
            output.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    pub fn output(&self, root: &Path) -> String {
        let binary = root.join(".target/debug/seed-probe");

        String::from_utf8(checked(&mut command(binary, root)).stdout)
            .unwrap()
            .trim()
            .to_string()
    }

    pub fn ready_worktrees(&self) -> (PathBuf, PathBuf) {
        self.cargo(&self.primary, "build", "dev");
        let head = self.head(&self.primary);
        let local = self.worktree("local", &head);
        self.seed(&local);
        assert!(self.cargo(&local, "build", "dev"));
        let donor = self.worktree("donor", &head);
        self.cargo(&donor, "build", "dev");

        (local, donor)
    }
}

fn command(program: impl AsRef<std::ffi::OsStr>, root: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(root);
    for name in [
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "WM_COLD_TARGET",
    ] {
        command.env_remove(name);
    }

    command
}

fn checked(command: &mut Command) -> Output {
    let output = command.output().expect("run fixture command");
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    output
}

pub fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub fn stale_marker(root: &Path, bytes: &[u8]) {
    let path = root.join(".target/.seed-head");
    fs::write(&path, bytes).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(SystemTime::UNIX_EPOCH))
        .unwrap();
}

pub fn marker(root: &Path) -> (Vec<u8>, SystemTime) {
    let path = root.join(".target/.seed-head");

    (
        fs::read(&path).unwrap(),
        fs::metadata(path).unwrap().modified().unwrap(),
    )
}

/// `package/unit` for every development unit below `root`'s target, sorted.
pub fn units(root: &Path) -> Vec<String> {
    let names = |path: &Path| -> Vec<String> {
        fs::read_dir(path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    };
    let build = root.join(".target/debug/build");
    let mut found: Vec<String> = names(&build)
        .into_iter()
        .flat_map(|package| {
            let units = names(&build.join(&package));
            units
                .into_iter()
                .map(move |unit| format!("{package}/{unit}"))
        })
        .collect();
    found.sort_unstable();
    found
}
