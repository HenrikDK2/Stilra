//! Delete exactly the reused regex-lite outputs, under Cargo's own locks, through a directory
//! descriptor; anything unprovable is `Error::Unsafe` so Cargo cleans the crate instead.

use crate::cargo::HOST_PROFILE;
use crate::inputs::{identity, stat_identity};
use crate::json::Json;
use crate::py::{self, join1};
use crate::{Error, field, os_error};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;

type Record = (Vec<u8>, Vec<u8>, Json);

fn ensure(condition: bool) -> Result<(), Error> {
    if condition {
        Ok(())
    } else {
        Err(Error::Unsafe)
    }
}

fn identify(path: &[u8]) -> Result<Json, Error> {
    identity(path).map_err(|error| os_error(&error, path))
}

fn realpath(path: &[u8]) -> Result<Vec<u8>, Error> {
    py::realpath(path).map_err(|error| os_error(&error, path))
}

fn is_regex(state: &Json, item: &Json) -> bool {
    let registry = state
        .get("registry")
        .and_then(Json::as_arr)
        .unwrap_or_default();
    let manifest = item
        .get("manifest_path")
        .and_then(Json::as_bytes)
        .unwrap_or_default();
    item.get("target").and_then(|target| target.get("name")) == Some(&Json::str("regex_lite"))
        && registry.contains(&Json::Str(py::dirname(manifest)))
}

fn record(path: &[u8], build: &[u8]) -> Result<Record, Error> {
    let resolved = realpath(path)?;
    let parent = py::dirname(&resolved);
    let parts = py::relparts(&parent, build).map_err(|error| Error::Fail(error.to_string()))?;
    let expected_name = |hash: &[u8]| [b"libregex_lite-", hash, py::extension(&resolved)].concat();
    ensure(
        parts.len() == 5
            && parts[0] == HOST_PROFILE.as_bytes()
            && parts[1] == b"build"
            && parts[2] == b"regex-lite"
            && parts[4] == b"out"
            && py::basename(&resolved) == expected_name(&parts[3]),
    )?;
    let value = identify(path)?;
    let mode = value
        .as_arr()
        .and_then(|stat| stat.get(2))
        .and_then(|mode| match mode {
            Json::Int(mode) => Some(*mode),
            _ => None,
        });
    ensure(mode.is_some_and(|mode| mode & 0o170_000 == 0o100_000))?;
    Ok((path.to_vec(), resolved, value))
}

/// The two reused regex-lite outputs, their one parent and its identity.
fn library(
    state: &Json,
    units: &[Json],
    build: &[u8],
) -> Result<(Vec<Record>, Vec<u8>, Json), Error> {
    let version = state
        .get("compiler")
        .and_then(|compiler| compiler.get("version"));
    ensure(version == Some(&Json::str(crate::graph::PIN)))?;
    let selected: Vec<&Json> = units.iter().filter(|item| is_regex(state, item)).collect();
    ensure(selected.len() == 1)?;
    let item = selected[0];
    let paths = field(item, "filenames")?.as_arr().unwrap_or_default();
    let mut extensions: Vec<&[u8]> = paths
        .iter()
        .map(|path| py::extension(path.as_bytes().unwrap_or_default()))
        .collect();
    extensions.sort();
    // Cargo of the pin omits this JSON field and disables incremental for registry sources.
    let incremental = field(item, "profile")?
        .get("incremental")
        .unwrap_or(&Json::Bool(false));
    ensure(
        field(field(item, "target")?, "kind")? == &Json::strs(["lib"])
            && *incremental == Json::Bool(false)
            && paths.len() == 2
            && extensions == [&b".rlib"[..], b".rmeta"],
    )?;
    let mut records = Vec::new();
    for path in paths {
        records.push(record(path.as_bytes().unwrap_or_default(), build)?);
    }
    let mut parents: Vec<Vec<u8>> = records
        .iter()
        .map(|record| py::dirname(&record.1))
        .collect();
    parents.dedup();
    ensure(parents.len() == 1)?;
    let parent = parents.remove(0);
    let parent_identity = identify(&parent)?;
    Ok((records, parent, parent_identity))
}

fn resolved(directories: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, Error> {
    let mut paths = directories
        .iter()
        .map(|path| realpath(path))
        .collect::<Result<Vec<_>, _>>()?;
    crate::json::py_sort(&mut paths);
    paths.dedup();
    Ok(paths)
}

/// Remove the reused regex-lite `.rlib`/`.rmeta` only when every identity is proven.
pub fn invalidate(
    state: &Json,
    units: &[Json],
    directories: &[Vec<u8>],
    locked: &[Vec<u8>],
) -> Result<(), Error> {
    let target = realpath(&directories[0])?;
    let build = realpath(&directories[1])?;
    ensure(resolved(directories)? == locked)?;
    let (records, parent, parent_identity) = library(state, units, &build)?;
    let paths = [
        join1(&build, format!("{HOST_PROFILE}/.cargo-build-lock")),
        join1(&target, format!("{HOST_PROFILE}/.cargo-lock")),
        join1(&target, format!("{HOST_PROFILE}/.cargo-artifact-lock")),
    ];
    let mut handles: Vec<File> = Vec::new();
    for path in &paths {
        ensure(realpath(path)? == *path && py::isfile(path))?;
        handles.push(crate::cache::directory_lock(path)?);
    }
    ensure(resolved(directories)? == locked)?;
    for (path, handle) in paths.iter().zip(&handles) {
        let held = handle.metadata().map_err(|error| os_error(&error, path))?;
        ensure(identify(path)? == Json::Arr(stat_identity(&held)))?;
    }
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(crate::sys::O_DIRECTORY | crate::sys::O_NOFOLLOW);
    let descriptor = options
        .open(py::path(&parent))
        .map_err(|error| os_error(&error, &parent))?;
    let held = descriptor
        .metadata()
        .map_err(|error| os_error(&error, &parent))?;
    ensure(Json::Arr(stat_identity(&held)) == parent_identity)?;
    for (path, resolved, value) in &records {
        let name = py::basename(resolved);
        let entry =
            crate::sys::entry_at(&descriptor, name).map_err(|error| os_error(&error, name))?;
        let entry = entry.metadata().map_err(|error| os_error(&error, name))?;
        ensure(
            realpath(path)? == *resolved
                && identify(path)? == *value
                && Json::Arr(stat_identity(&entry)) == *value,
        )?;
    }
    for (_, resolved, _) in &records {
        let name = py::basename(resolved);
        crate::sys::unlink_at(&descriptor, name).map_err(|error| os_error(&error, name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
