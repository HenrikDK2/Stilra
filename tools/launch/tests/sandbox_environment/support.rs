use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use stilra_tool_common::testing::TempDir;

/// The directory of the host's coreutils: fixtures run with a cleared environment, and a
/// sandbox has no `/bin/mkdir`, so they find their tools through `FIXTURE_TOOLS`.
fn fixture_tools() -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join("mkdir").is_file() && dir.join("sleep").is_file())
        .expect("coreutils (mkdir, sleep) on PATH")
}

pub struct Sandbox {
    pub root: TempDir,
    pub repo: PathBuf,
    pub passwd_home: PathBuf,
}

impl Sandbox {
    pub fn new() -> Self {
        let root = TempDir::new("stilra-sandbox");
        let repo = root.join("repo");
        let passwd_home = root.join("passwd-home");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        fs::write(repo.join("Cargo.lock"), "locked fixture\n").unwrap();
        // The profile directory above this unit-test binary holds the fixture (no
        // CARGO_BIN_EXE_* in unit tests).
        let exe = std::env::current_exe().unwrap();
        let cargo = exe
            .ancestors()
            .skip(1)
            .map(|dir| dir.join("launch-fixture-cargo"))
            .find(|path| path.is_file())
            .expect("launch-fixture-cargo missing: build stilra-launch's bins");
        std::os::unix::fs::symlink(cargo, root.join("bin/cargo")).unwrap();
        Self {
            root,
            repo,
            passwd_home,
        }
    }

    pub fn command(&self, name: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .arg("--exact")
            .arg(format!("sandbox_env::tests::{name}"))
            .args(["--ignored", "--nocapture"])
            .env_clear()
            .env("PATH", self.root.join("bin"))
            .env("FIXTURE_TOOLS", fixture_tools())
            .env("SANDBOX_TEST_ROOT", self.root.path())
            .env("SANDBOX_CARGO_LOG", self.root.join("cargo.log"))
            .env(
                "SANDBOX_CARGO_COMMAND_LOG",
                self.root.join("cargo-commands.log"),
            )
            .current_dir(&self.repo);
        command
    }

    pub fn registry_command(&self, expected: &Path) -> Command {
        let mut command = self.command("registry_child");
        command.env("SANDBOX_EXPECTED_CARGO_HOME", expected);
        command
    }

    pub fn run(&self, mut command: Command) -> Output {
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);

        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!("sandbox helper timed out: {output:?}");
            }

            std::thread::sleep(Duration::from_millis(10));
        }

        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "sandbox helper failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    pub fn assert_fetch_home(&self, expected: &Path) {
        let log = fs::read_to_string(self.root.join("cargo.log")).unwrap();
        assert_eq!(log, format!("{}\n", expected.display()));
    }
}
