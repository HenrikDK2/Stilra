//! Locks, atomic stamp publication and the final `exec` behind the launcher cache.

use crate::inputs::digest;
use crate::json::{self, Json};
use crate::py::{self, join1};
use crate::{Error, os_error};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;

/// Write `value` beside `path` and rename it into place.
pub fn publish(path: &[u8], value: &Json) -> Result<(), Error> {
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

pub fn resolved(directories: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, Error> {
    let mut paths = Vec::new();
    for path in directories {
        paths.push(py::realpath(path).map_err(|error| os_error(&error, path))?);
    }
    json::py_sort(&mut paths);
    paths.dedup();
    Ok(paths)
}

/// Lock each distinct resolved directory; returns the sorted resolved set.
pub fn lock(held: &mut Vec<File>, directories: &[Vec<u8>]) -> Result<Vec<Vec<u8>>, Error> {
    let paths = resolved(directories)?;
    for directory in &paths {
        let folder = join1(directory, ".stilra-launchers");
        std::fs::create_dir_all(py::path(&folder)).map_err(|error| os_error(&error, &folder))?;
        held.push(directory_lock(&join1(&folder, "lock"))?);
    }
    Ok(paths)
}

pub fn execute(binary: &[u8], arguments: &[Vec<u8>]) -> Error {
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

pub fn binary_of(saved: &Json) -> &[u8] {
    saved
        .get("binary")
        .and_then(Json::as_arr)
        .and_then(|binary| binary.first())
        .and_then(Json::as_bytes)
        .unwrap_or_default()
}

pub fn stamp_path(target: &[u8], root: &[u8], tool: &str) -> Vec<u8> {
    py::join(
        target,
        &[
            b".stilra-launchers",
            digest(&Json::str(root)).as_bytes(),
            format!("{tool}.json").as_bytes(),
        ],
    )
}
