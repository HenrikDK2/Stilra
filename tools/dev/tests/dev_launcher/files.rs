//! File, process and stamp helpers for the host launcher regression.

use super::support::{Env, Out};
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use stilra_tool_common::json::Json;

/// `stat` identity compared before and after to prove a file was not rewritten or replaced.
#[derive(Debug, PartialEq, Clone)]
pub struct Identity([i64; 8]);

pub fn identity(path: impl AsRef<Path>) -> Identity {
    let meta =
        fs::metadata(path.as_ref()).unwrap_or_else(|e| panic!("{}: {e}", path.as_ref().display()));
    Identity([
        meta.dev() as i64,
        meta.ino() as i64,
        i64::from(meta.mode()),
        meta.size() as i64,
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec(),
    ])
}

pub fn exec<S: AsRef<OsStr>>(program: impl AsRef<OsStr>, args: &[S], cwd: &Path, env: &Env) -> Out {
    let output = Command::new(program.as_ref())
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .output()
        .unwrap_or_else(|e| panic!("{:?}: {e}", program.as_ref()));
    Out {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

pub fn which(name: &str, path: &str) -> Option<PathBuf> {
    path.split(':')
        .map(|dir| Path::new(dir).join(name))
        .find(|candidate| {
            fs::metadata(candidate)
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

pub fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Rewrite `path` and restore its timestamps, so only content (not metadata) changed.
pub fn rewrite(path: &Path, text: &str) {
    let before = fs::metadata(path).unwrap();
    fs::write(path, text).unwrap();
    let times = fs::FileTimes::new()
        .set_accessed(before.accessed().unwrap())
        .set_modified(before.modified().unwrap());
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(times)
        .unwrap();
}

pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if fs::metadata(entry.path()).unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

pub fn merged(base: &Env, extra: &Env) -> Env {
    base.iter()
        .chain(extra)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

pub fn env_of(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

pub fn flag(json: &Json, key: &str) -> bool {
    json.get(key)
        .as_bool()
        .unwrap_or_else(|| panic!("{key} is not a boolean in {}", json.write()))
}

pub fn text(json: &Json, key: &str) -> String {
    json.get(key)
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not text"))
        .to_owned()
}

/// The `<target>/.stilra-launchers/<digest>/<tool>.json` validation stamp path.
pub fn stamp_file(target: &Path, tool: &str) -> PathBuf {
    let directory = target.join(".stilra-launchers");
    let found = fs::read_dir(&directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(format!("{tool}.json")));
    found
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("missing validation stamp {tool} in {}", target.display()))
}

pub fn stamp_of(target: &Path, tool: &str) -> Json {
    Json::parse(&read(&stamp_file(target, tool))).unwrap()
}

pub fn owners(target: &Path) -> PathBuf {
    target.join(".stilra-launchers/owners.json")
}
