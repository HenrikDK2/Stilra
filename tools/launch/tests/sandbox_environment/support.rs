use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The directory of the host's coreutils: fixtures run with a cleared environment, and a
/// sandbox has no `/bin/mkdir`, so they find their tools through `FIXTURE_TOOLS`.
fn fixture_tools() -> std::path::PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .find(|dir| dir.join("mkdir").is_file() && dir.join("sleep").is_file())
        .expect("coreutils (mkdir, sleep) on PATH")
}

pub struct Sandbox {
    pub root: PathBuf,
    pub repo: PathBuf,
    pub passwd_home: PathBuf,
}

impl Sandbox {
    pub fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "stilra-sandbox-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let repo = root.join("repo");
        let passwd_home = root.join("passwd-home");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        fs::write(repo.join("Cargo.lock"), "locked fixture\n").unwrap();
        std::os::unix::fs::symlink(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sandbox_environment/cargo.sh"),
            root.join("bin/cargo"),
        )
        .unwrap();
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
            .env("SANDBOX_TEST_ROOT", &self.root)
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

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
