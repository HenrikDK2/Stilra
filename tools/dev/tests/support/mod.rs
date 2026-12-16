//! Test helpers: temporary git repositories and command results.
#![allow(dead_code, reason = "each test file uses part of the helpers")]

use std::path::PathBuf;
use std::process::Command;
use stilra_tool_common::testing::TempDir;

pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub struct Repo {
    pub dir: PathBuf,
    _root: TempDir,
}

impl Repo {
    /// A fresh repository on `branch` with one commit; `nest` is a directory below the temp root.
    pub fn new(branch: &str, nest: &str) -> Repo {
        let root = TempDir::new("stilra-test");
        let dir = root.join(nest);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir, _root: root };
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
}
