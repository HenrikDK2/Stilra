//! Validate the bounded host-tool cache and execute the exact Cargo artifact.

use crate::cargo::{build, compiler, run, topology};
use crate::inputs::{self, Env, digest, identity};
use crate::json::{self, Json};
use crate::py::{self, join1};
use crate::{Error, artifacts, field, os_error};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;

/// Write `value` beside `path` and rename it into place.
fn publish(path: &[u8], value: &Json) -> Result<(), Error> {
    let directory = py::dirname(path);
    std::fs::create_dir_all(py::path(&directory)).map_err(|error| os_error(&error, &directory))?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut attempt = 0u32;
    let (temporary, mut output) = loop {
        let name = format!(
            ".launcher-{}-{}-{attempt}",
            std::process::id(),
            stamp.as_nanos()
        );
        let temporary = join1(&directory, name);
        let mut options = OpenOptions::new();
        match options
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(py::path(&temporary))
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1
            }
            Err(error) => return Err(os_error(&error, &temporary)),
        }
    };
    let written = output
        .write_all(&json::encode(value, false))
        .and_then(|()| std::fs::rename(py::path(&temporary), py::path(path)));
    if let Err(error) = written {
        let _ignored = std::fs::remove_file(py::path(&temporary));
        return Err(os_error(&error, &temporary));
    }
    Ok(())
}

/// Open `path` for append and hold an exclusive `flock` on it (close-on-exec).
pub fn directory_lock(path: &[u8]) -> Result<File, Error> {
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(py::path(path));
    let file = file.map_err(|error| os_error(&error, path))?;
    file.lock().map_err(|error| os_error(&error, path))?;
    Ok(file)
}

fn resolved(directories: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, Error> {
    let mut paths = Vec::new();
    for path in directories {
        paths.push(py::realpath(path).map_err(|error| os_error(&error, path))?);
    }
    json::py_sort(&mut paths);
    paths.dedup();
    Ok(paths)
}

/// Lock each distinct resolved directory; returns the sorted resolved set.
fn lock(held: &mut Vec<File>, directories: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, Error> {
    let paths = resolved(directories)?;
    for directory in &paths {
        let folder = join1(directory, ".stilra-launchers");
        std::fs::create_dir_all(py::path(&folder)).map_err(|error| os_error(&error, &folder))?;
        held.push(directory_lock(&join1(&folder, "lock"))?);
    }
    Ok(paths)
}

fn execute(binary: &[u8], arguments: &[Vec<u8>]) -> Error {
    let program = if binary.contains(&b'/') {
        binary.to_vec()
    } else {
        join1(b".", binary)
    };
    let error = std::process::Command::new(py::path(&program))
        .arg0(py::path(binary))
        .args(arguments.iter().map(|argument| py::path(argument)))
        .exec();
    let text = error.to_string();
    eprintln!(
        "launcher: {}: {}",
        String::from_utf8_lossy(binary),
        text.split(" (os error").next().unwrap_or(&text)
    );
    Error::Exit(if error.raw_os_error() == Some(2) {
        127
    } else {
        126
    })
}

fn snapshot(
    root: &[u8],
    tool: &str,
    environment: &Env,
    compiler: &Json,
    previous: Option<&Json>,
) -> Result<Json, Error> {
    let parts = crate::graph::components(tool);
    let mut state =
        crate::inventory::snapshot(root, tool, environment, compiler, previous, &parts)?;
    let key = artifacts::compiler_key(&state)?;
    state.set("compiler_key", key);
    Ok(state)
}

fn selection(root: &[u8], environment: &Env) -> Result<Json, Error> {
    inputs::selection(root, environment).map_err(|error| Error::Fail(error.to_string()))
}

fn require_selection(
    root: &[u8],
    environment: &Env,
    selected: &Json,
    directories: &[Vec<u8>],
    locked: &[Vec<u8>],
) -> Result<(), Error> {
    if selection(root, environment)? != *selected || resolved(directories)? != locked {
        return Err(Error::Changed);
    }
    Ok(())
}

fn binary_of(saved: &Json) -> &[u8] {
    saved
        .get("binary")
        .and_then(Json::as_arr)
        .and_then(|binary| binary.first())
        .and_then(Json::as_bytes)
        .unwrap_or_default()
}

fn stamp_path(target: &[u8], root: &[u8], tool: &str) -> Vec<u8> {
    py::join(
        target,
        &[
            b".stilra-launchers",
            digest(&Json::str(root)).as_bytes(),
            format!("{tool}.json").as_bytes(),
        ],
    )
}

fn validate(
    root: &[u8],
    tool: &str,
    environment: &Env,
    held: &mut Vec<File>,
) -> Result<Vec<u8>, Error> {
    let selected = selection(root, environment)?;
    let directories = topology(root, environment)?;
    let locked = lock(held, &directories)?;
    require_selection(root, environment, &selected, &directories, &locked)?;
    let location = stamp_path(&directories[0], root, tool);
    let saved = inputs::read_json(&location);
    if inputs::current(&saved, root, environment) {
        require_selection(root, environment, &selected, &directories, &locked)?;
        return Ok(binary_of(&saved).to_vec());
    }
    let active_compiler = compiler(root, environment)?;
    let mut before = snapshot(root, tool, environment, &active_compiler, Some(&saved))?;
    let owners_path = py::join(&directories[1], &[b".stilra-launchers", b"owners.json"]);
    let mut owners = inputs::read_json(&owners_path);
    let regex = format!("regex-lite@{}", inputs::REGEX);
    for _attempt in 0..3 {
        require_selection(root, environment, &selected, &directories, &locked)?;
        let registry = crate::registry::verify(&before)?;
        let (binary, units) = build(root, tool, environment)?;
        let mut after = snapshot(root, tool, environment, &active_compiler, Some(&before))?;
        if !inputs::stable(&before, &after) {
            return Err(Error::Changed);
        }
        after.set("registry", Json::strs(registry));
        let mut dirty = artifacts::ownership(&after, tool, &units, &mut owners)?;
        if !dirty.is_empty() {
            if dirty.contains(&regex) {
                match crate::invalidate::invalidate(&after, &units, &directories, &locked) {
                    Ok(()) => dirty.retain(|name| *name != regex),
                    // Exact deletion is unprovable (other toolchain, shared or seeded build
                    // dir): have Cargo rebuild just this crate under its own locks.
                    Err(Error::Unsafe) => {}
                    Err(error) => return Err(error),
                }
            }
            let mut arguments = vec!["cargo", "clean", "--quiet", "--locked", "--profile", "dev"];
            arguments.extend(dirty.iter().flat_map(|name| ["-p", name.as_str()]));
            run(root, environment, &arguments, false)?;
            before = after;
            continue;
        }
        let binary_identity = identity(&binary).map_err(|error| os_error(&error, &binary))?;
        let selectors =
            inputs::selectors(root, environment).map_err(|error| Error::Fail(error.to_string()))?;
        let eligible =
            crate::eligible::eligible(&after, tool, environment, &units, &binary, &selectors)?;
        after.set(
            "binary",
            Json::Arr(vec![Json::str(&binary), binary_identity]),
        );
        after.set("target", Json::str(&directories[0]));
        after.set("build_directory", Json::str(&directories[1]));
        after.set("eligible", Json::Bool(eligible));
        if topology(root, environment)? != directories
            || compiler(root, environment)? != active_compiler
        {
            return Err(Error::Changed);
        }
        require_selection(root, environment, &selected, &directories, &locked)?;
        let checked = snapshot(root, tool, environment, &active_compiler, Some(&after))?;
        if !inputs::stable(&after, &checked) {
            return Err(Error::Changed);
        }
        for item in &units {
            let key = digest(field(item, "filenames")?);
            if !artifacts::artifacts_match(field(&owners, &key)?) {
                return Err(Error::Changed);
            }
        }
        require_selection(root, environment, &selected, &directories, &locked)?;
        publish(&owners_path, &owners)?;
        publish(&location, &after)?;
        return Ok(binary);
    }
    Err(Error::Fail(
        "launcher inputs or artifacts changed during validation; try again".into(),
    ))
}

/// `ROOT stilra-TOOL ARGS...`: exec the tool, or return the error to report.
pub fn main(arguments: Vec<Vec<u8>>) -> Result<std::convert::Infallible, Error> {
    let [root, package, arguments @ ..] = &arguments[..] else {
        return Err(Error::Fail(format!(
            "not enough values to unpack (expected at least 2, got {})",
            arguments.len()
        )));
    };
    let root = py::realpath(root).map_err(|error| os_error(&error, root))?;
    let tool =
        String::from_utf8_lossy(package.strip_prefix(b"stilra-").unwrap_or(package)).into_owned();
    if !inputs::TOOLS.contains(&tool.as_str()) {
        return Err(Error::Fail("unknown host tool".into()));
    }
    let mut environment = Env(std::env::vars_os()
        .map(|(k, v)| (k.into_encoded_bytes(), v.into_encoded_bytes()))
        .collect());
    let previous = match environment.get("PWD") {
        Some(value) => value.to_vec(),
        None => py::cwd().map_err(|error| Error::Fail(error.to_string()))?,
    };
    environment.set("OLDPWD", previous);
    environment.set("PWD", root.clone());
    let location = stamp_path(&inputs::target_hint(&root, &environment), &root, &tool);
    let saved = inputs::read_json(&location);
    if inputs::valid_header(&saved, &root, &environment) {
        let mut held = Vec::new();
        let directories = ["target", "build_directory"].map(|key| {
            saved
                .get(key)
                .and_then(Json::as_bytes)
                .unwrap_or_default()
                .to_vec()
        });
        let locked = lock(&mut held, &directories)?;
        if inputs::current(&saved, &root, &environment) && resolved(&directories)? == locked {
            return Err(execute(binary_of(&saved), arguments));
        }
    }
    for _attempt in 0..3 {
        let mut held = Vec::new();
        match validate(&root, &tool, &environment, &mut held) {
            // The lock descriptors close on successful exec, after the executable is opened.
            Ok(binary) => return Err(execute(&binary, arguments)),
            Err(Error::Changed) => {}
            Err(error) => return Err(error),
        }
    }
    Err(Error::Fail(
        "launcher inputs changed during validation; try again".into(),
    ))
}
