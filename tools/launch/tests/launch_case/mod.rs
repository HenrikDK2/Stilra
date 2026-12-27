//! Shared disposable root, file helpers and process-group cleanup for launch fixture cases.
#![allow(
    dead_code,
    reason = "each test crate uses a subset of the shared helpers"
)]

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use stilra_tool_common::json::Json;
use stilra_tool_common::persist::Scratch;
use stilra_tool_common::testing::TempDir;

/// A disposable root plus helpers; spawned process groups are killed on drop.
pub struct LaunchCase {
    pub root: TempDir,
    children: RefCell<Vec<u32>>,
}

/// A spawned fixture process leading its own process group.
pub struct Spawned(pub Child, Scratch);

impl LaunchCase {
    pub fn new(prefix: &str) -> Self {
        Self {
            root: TempDir::new(prefix),
            children: RefCell::new(Vec::new()),
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn write(&self, name: &str, contents: &str) -> PathBuf {
        self.root.write(name, contents)
    }

    /// Starts the command in its own process group with private output files.
    pub fn spawn(&self, mut command: Command) -> Spawned {
        // Some fixtures run Git and inspect every file in their working tree.
        let output =
            Scratch::new(&std::env::temp_dir(), "launch-output").expect("fixture output directory");
        let stdout = File::create(output.path().join("stdout")).expect("open fixture stdout");
        let stderr = File::create(output.path().join("stderr")).expect("open fixture stderr");
        let child = command
            .stdout(Stdio::from(stdout))
            .stderr(Stdio::from(stderr))
            .process_group(0)
            .spawn()
            .expect("spawn fixture");
        self.children.borrow_mut().push(child.id());
        Spawned(child, output)
    }

    /// Runs the command to completion in its own process group.
    pub fn run(&self, command: Command, timeout: Duration, reason: &str) -> Output {
        self.finish(self.spawn(command), timeout, reason)
    }

    /// Waits up to the deadline, then takes a snapshot of both streams.
    pub fn finish(&self, child: Spawned, timeout: Duration, reason: &str) -> Output {
        let Spawned(mut child, output) = child;
        let deadline = Instant::now() + timeout;
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                kill_group(child.id());
                child.wait().expect("reap timed-out fixture");
                panic!("{reason}");
            }
            std::thread::sleep(Duration::from_millis(10));
        };

        let collect = |name| {
            let file = File::open(output.path().join(name)).expect("open fixture output");
            let length = file.metadata().expect("fixture output size").len();
            let mut bytes = Vec::new();
            file.take(length)
                .read_to_end(&mut bytes)
                .expect("read fixture output");
            bytes
        };
        Output {
            status,
            stdout: collect("stdout"),
            stderr: collect("stderr"),
        }
    }

    /// JSON records of `calls.jsonl`; empty when the log does not exist.
    pub fn events(&self) -> Vec<Json> {
        match fs::read_to_string(self.root.join("calls.jsonl")) {
            Ok(text) => text
                .lines()
                .map(|line| Json::parse(line).expect("calls.jsonl line"))
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for LaunchCase {
    fn drop(&mut self) {
        for pid in self.children.borrow().iter() {
            kill_group(*pid);
        }
    }
}

pub fn kill_group(pid: u32) {
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{pid}")])
        .stderr(Stdio::null())
        .status();
}

/// Modification time in nanoseconds since the epoch.
pub fn mtime_ns(path: &Path) -> i128 {
    let meta = fs::metadata(path).unwrap();
    i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec())
}

/// Every file named `name` below `dir`, recursively.
pub fn find_named(dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(find_named(&path, name));
        } else if path.file_name().is_some_and(|n| n == name) {
            found.push(path);
        }
    }
    found
}

/// First directory on `PATH` holding an executable `name`.
pub fn which(name: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("{name} on PATH"))
}

/// Sends SIGTERM to one process.
pub fn term(pid: u32) {
    let _ = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status();
}

/// File names directly in `dir` that satisfy `keep`; empty when `dir` does not exist.
pub fn names_in(dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| keep(name))
        .collect();
    names.sort();
    names
}

/// Recursive copy that keeps symbolic links as links.
pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type().unwrap();
        if kind.is_symlink() {
            std::os::unix::fs::symlink(fs::read_link(&source).unwrap(), &target).unwrap();
        } else if kind.is_dir() {
            copy_tree(&source, &target);
        } else {
            fs::copy(&source, &target).unwrap();
        }
    }
}
