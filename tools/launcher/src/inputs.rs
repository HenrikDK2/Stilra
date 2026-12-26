//! Bounded inputs for the three host tools; unknown Cargo inputs never get a fast stamp.

use crate::json::{self, Json};
use crate::py;
use crate::realpath::Links;
use std::io;
use std::os::unix::fs::MetadataExt;

pub const VERSION: i128 = 7;
pub const REGEX: &str = "0.1.9";
pub const TOOLS: [&str; 3] = ["dev", "bench", "launch"];

/// The process environment as the launcher validates it (`PWD` and `OLDPWD` rebased).
#[derive(Clone, PartialEq)]
pub struct Env(pub Vec<(Vec<u8>, Vec<u8>)>);

impl Env {
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|(key, _)| key == name.as_bytes())
            .map(|(_, value)| &value[..])
    }

    /// `environment.get(name, default)`.
    pub fn get_or(&self, name: &str, default: &[u8]) -> Vec<u8> {
        self.get(name).unwrap_or(default).to_vec()
    }

    pub fn set(&mut self, name: &str, value: Vec<u8>) {
        match self.0.iter_mut().find(|(key, _)| key == name.as_bytes()) {
            Some(slot) => slot.1 = value,
            None => self.0.push((name.as_bytes().to_vec(), value)),
        }
    }

    /// The recorded environment, without what shells rewrite on every call.
    pub fn json(&self) -> Json {
        const BOOKKEEPING: [&[u8]; 3] = [b"_", b"SHLVL", b"OLDPWD"];
        Json::Obj(
            self.0
                .iter()
                .filter(|(key, _)| !BOOKKEEPING.contains(&&key[..]))
                .map(|(key, value)| (key.clone(), Json::str(value)))
                .collect(),
        )
    }

    /// `PATH` entries, split like `str.split(os.pathsep)`.
    pub fn path_entries(&self) -> Vec<Vec<u8>> {
        self.get("PATH")
            .unwrap_or_default()
            .split(|byte| *byte == b':')
            .map(<[u8]>::to_vec)
            .collect()
    }
}

/// SHA-256 of the canonical (sorted, compact) JSON encoding.
pub fn digest(value: &Json) -> String {
    crate::sha256::sha256(&json::encode(value, true))
}

pub fn stat_identity(meta: &std::fs::Metadata) -> Vec<Json> {
    vec![
        Json::Int(meta.dev().into()),
        Json::Int(meta.ino().into()),
        Json::Int(meta.mode().into()),
        Json::Int(meta.size().into()),
        Json::Int(i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec())),
        Json::Int(i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec())),
    ]
}

/// `lstat` identity; a symlink adds its text, resolution and the target's identity.
pub fn identity(value: &[u8]) -> io::Result<Json> {
    identity_among(value, &mut Links::default())
}

/// [`identity`] of one of many files, which share the links to their directories.
pub fn identity_among(value: &[u8], links: &mut Links) -> io::Result<Json> {
    let meta = std::fs::symlink_metadata(py::path(value))?;
    let mut result = stat_identity(&meta);
    if meta.file_type().is_symlink() {
        result.push(Json::Str(py::readlink(value)?));
        result.push(Json::Str(links.realpath(value)?));
        match std::fs::metadata(py::path(value)) {
            Ok(target) => result.extend(stat_identity(&target)),
            Err(error) if error.raw_os_error() == Some(2) => result.push(Json::Null),
            Err(error) => return Err(error),
        }
    }
    Ok(Json::Arr(result))
}

/// A JSON object from `path`, or an empty object for anything unreadable.
pub fn read_json(value: &[u8]) -> Json {
    match std::fs::read(py::path(value))
        .ok()
        .and_then(|text| json::parse(&text).ok())
    {
        Some(found) if found.is_obj() => found,
        _ => Json::obj(),
    }
}

fn absolute(value: Option<&Json>) -> bool {
    value
        .and_then(Json::as_bytes)
        .is_some_and(|text| py::isabs(text) && !text.contains(&0))
}

fn nonempty_obj(value: Option<&Json>) -> bool {
    value
        .and_then(Json::as_obj)
        .is_some_and(|fields| !fields.is_empty())
}

pub fn valid_header(saved: &Json, root: &[u8], tool: &str, environment: &Env) -> bool {
    if saved.get("version") != Some(&Json::Int(VERSION))
        || saved.get("tool") != Some(&Json::str(tool))
        || saved.get("root") != Some(&Json::str(root))
    {
        return false;
    }
    if saved.get("environment") != Some(&Json::str(digest(&environment.json())))
        || saved.get("eligible") != Some(&Json::Bool(true))
        || saved.get("routes") != Some(&routes(root, environment))
    {
        return false;
    }
    let binary = saved.get("binary").and_then(Json::as_arr);
    absolute(saved.get("target"))
        && absolute(saved.get("build_directory"))
        && nonempty_obj(saved.get("files"))
        && nonempty_obj(saved.get("directories"))
        && saved.get("absent").and_then(Json::as_arr).is_some()
        && binary.is_some_and(|binary| {
            binary.len() == 2
                && absolute(binary.first())
                && binary[0]
                    .as_bytes()
                    .is_some_and(|path| path.ends_with(format!("/stilra-{tool}").as_bytes()))
        })
}

/// Every recorded identity, listing and absence still holds.
pub fn current(saved: &Json, root: &[u8], tool: &str, environment: &Env) -> bool {
    valid_header(saved, root, tool, environment) && unchanged(saved).unwrap_or(false)
}

fn unchanged(saved: &Json) -> Option<bool> {
    let mut links = Links::default();
    for (path, record) in saved.get("files")?.as_obj()? {
        if identity_among(path, &mut links).ok()? != *record.as_arr()?.first()? {
            return Some(false);
        }
    }
    for (path, record) in saved.get("directories")?.as_obj()? {
        let record = record.as_arr()?;
        if identity_among(path, &mut links).ok()? != *record.first()? {
            return Some(false);
        }
        if Json::strs(py::listdir(path).ok()?) != *record.get(1)? {
            return Some(false);
        }
    }
    for path in saved.get("absent")?.as_arr()? {
        if py::lexists(path.as_bytes()?) {
            return Some(false);
        }
    }
    let binary = saved.get("binary")?.as_arr()?;
    Some(identity(binary[0].as_bytes()?).ok()? == binary[1])
}

pub fn stable(before: &Json, after: &Json) -> bool {
    [
        "root",
        "environment",
        "files",
        "directories",
        "absent",
        "routes",
        "compiler_key",
    ]
    .iter()
    .all(|key| before.get(key) == after.get(key))
}

pub use crate::routes::{routes, selection, selectors, target_hint};
