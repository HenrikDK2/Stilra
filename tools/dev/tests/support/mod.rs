//! Test helpers: temporary git repositories and the built `stilra-dev hook` binary.
#![allow(dead_code, reason = "each test file uses part of the helpers")]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub struct Repo {
    pub dir: PathBuf,
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

impl Repo {
    /// A fresh repository on `branch` with one commit; `nest` is a path below the temp root.
    pub fn new(branch: &str, nest: &str) -> Repo {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("stilra-hook-{}-{id}", std::process::id()));
        let dir = root.join(nest);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir };
        repo.git(&["init", "-q", "-b", branch]);
        repo.write("README.md", "start\n");
        repo.write(".gitignore", ".target/\n");
        repo.commit("first");

        repo
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&self.dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    pub fn write(&self, name: &str, content: &str) {
        let path = self.dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    /// Add a bare `origin` and push the current branch to it with upstream tracking.
    pub fn with_origin(&self) {
        let bare = self.dir.with_extension("origin.git");
        Command::new("git")
            .args(["init", "-q", "--bare"])
            .arg(&bare)
            .status()
            .unwrap();
        self.git(&["remote", "add", "origin", bare.to_str().unwrap()]);
        self.git(&["push", "-q", "-u", "origin", "HEAD"]);
    }

    pub fn hook(&self, name: &str, event: &str) -> Run {
        hook(name, event, &self.dir)
    }

    /// Run a Bash PreToolUse hook on `command` with this repository as the working directory.
    pub fn bash(&self, name: &str, command: &str) -> Run {
        self.hook(name, &bash_event(command, &self.dir))
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.dir.parent().unwrap_or(&self.dir));
    }
}

pub fn bash_event(command: &str, cwd: &Path) -> String {
    format!(
        "{{\"tool_input\":{{\"command\":{}}},\"cwd\":{}}}",
        quote(command),
        quote(&cwd.display().to_string())
    )
}

pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");

    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }

    out + "\""
}

pub fn hook(name: &str, event: &str, cwd: &Path) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .args(["hook", name])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();

    Run {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// Assert the run was blocked (exit 2) with `needle` in stderr.
pub fn assert_blocked(run: &Run, needle: &str, what: &str) {
    assert_eq!(
        run.code, 2,
        "{what}: expected a block, got {} {}",
        run.code, run.stderr
    );
    assert!(
        run.stderr.contains(needle),
        "{what}: stderr {:?} lacks {needle:?}",
        run.stderr
    );
}

pub fn assert_allowed(run: &Run, what: &str) {
    assert_eq!(run.code, 0, "{what}: refused: {}", run.stderr);
    assert!(
        run.stdout.trim().is_empty(),
        "{what}: unexpected output {}",
        run.stdout
    );
}

/// Run a Stop hook with an empty input in `repo`.
pub fn stop(repo: &Repo, name: &str) -> Run {
    let cwd = quote(&repo.dir.display().to_string());
    repo.hook(name, &format!("{{\"tool_input\":{{}},\"cwd\":{cwd}}}"))
}

/// A Stop hook block: exit 0 with a `block` decision that mentions `needle`.
pub fn blocked_stop(run: &Run, needle: &str, what: &str) {
    assert_eq!(run.code, 0, "{what}");
    assert!(
        run.stdout.contains("\"decision\":\"block\""),
        "{what}: not blocked: {} {}",
        run.stdout,
        run.stderr
    );
    assert!(
        run.stdout.contains(needle),
        "{what}: {} lacks {needle}",
        run.stdout
    );
}
