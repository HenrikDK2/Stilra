//! Paths that select Cargo, the compiler and the target directory.

use crate::inputs::{Env, identity};
use crate::json::{self, Json};
use crate::py::{self, join1};
use std::io;

/// Cargo and rustup homes as `selectors` resolves them: relative to the repository.
pub fn homes(root: &[u8], environment: &Env) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let home = environment.get_or("HOME", b"");
    let cargo = environment.get_or("CARGO_HOME", &join1(&home, ".cargo"));
    let rustup = environment.get_or("RUSTUP_HOME", &join1(&home, ".rustup"));
    Ok((
        py::abspath(&join1(root, cargo))?,
        py::abspath(&join1(root, rustup))?,
    ))
}

/// Configuration, toolchain files and compiler and linker commands selected via PATH.
pub fn selectors(root: &[u8], environment: &Env) -> io::Result<Vec<Vec<u8>>> {
    let mut paths = vec![join1(root, "tools/scripts/dev/mold-linker")];
    let mut parent = root.to_vec();
    loop {
        for name in [
            ".cargo/config",
            ".cargo/config.toml",
            "rust-toolchain",
            "rust-toolchain.toml",
        ] {
            paths.push(join1(&parent, name));
        }
        let up = py::dirname(&parent);
        if up == parent {
            break;
        }
        parent = up;
    }
    let (cargo_home, rustup_home) = homes(root, environment)?;
    paths.push(join1(&cargo_home, "config"));
    paths.push(join1(&cargo_home, "config.toml"));
    paths.push(join1(&rustup_home, "settings.toml"));
    for command in ["cargo", "rustc", "rustup", "cc", "wild", "mold"] {
        for directory in environment.path_entries() {
            let path = py::abspath(&py::join(root, &[&directory, command.as_bytes()]))?;
            let found = py::isfile(&path) && crate::sys::executable(&path);
            paths.push(path);
            if found {
                break;
            }
        }
    }
    json::py_sort(&mut paths);
    paths.dedup();
    Ok(paths)
}

/// Routes plus the identity (or absence) of every selector.
pub fn selection(root: &[u8], environment: &Env) -> io::Result<Json> {
    let mut entries = Vec::new();
    for path in selectors(root, environment)? {
        let value = if py::lexists(&path) {
            identity(&path)?
        } else {
            Json::Null
        };
        entries.push(Json::Arr(vec![Json::Str(path), value]));
    }
    Ok(Json::Arr(vec![
        routes(root, environment),
        Json::Arr(entries),
    ]))
}

/// Where Cargo will most likely put the target directory; only locates the stamp.
pub fn target_hint(root: &[u8], environment: &Env) -> Vec<u8> {
    for name in ["CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"] {
        if let Some(value) = environment.get(name) {
            return py::abspath(&join1(root, value)).unwrap_or_else(|_| join1(root, ".target"));
        }
    }
    let configured = std::fs::read(py::path(&join1(root, ".cargo/config.toml")))
        .map_err(|error| error.to_string())
        .and_then(|text| crate::toml::parse(&text));
    let target = configured
        .ok()
        .and_then(|config| match config.get("build") {
            None => Some(Json::str("target")),
            Some(build) if build.is_obj() => Some(
                build
                    .get("target-dir")
                    .cloned()
                    .unwrap_or(Json::str("target")),
            ),
            Some(_) => None,
        });
    match target.as_ref().and_then(Json::as_bytes) {
        Some(target) => {
            py::abspath(&join1(root, target)).unwrap_or_else(|_| join1(root, ".target"))
        }
        None => join1(root, ".target"),
    }
}

/// Resolved target hint, homes, build directory and PATH entries.
pub fn routes(root: &[u8], environment: &Env) -> Json {
    let home = environment.get_or("HOME", b"");
    let mut paths = vec![target_hint(root, environment)];
    paths.push(environment.get_or("CARGO_HOME", &join1(&home, ".cargo")));
    paths.push(environment.get_or("RUSTUP_HOME", &join1(&home, ".rustup")));
    if let Some(build) = environment
        .get("CARGO_BUILD_BUILD_DIR")
        .filter(|value| !value.is_empty())
    {
        paths.push(build.to_vec());
    }
    paths.extend(environment.path_entries());
    Json::Arr(
        paths
            .iter()
            .map(|path| {
                let joined = join1(root, path);
                Json::Str(py::realpath(&joined).unwrap_or(joined))
            })
            .collect(),
    )
}
