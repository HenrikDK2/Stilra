//! Validate the bounded host-tool cache and execute the exact Cargo artifact.

mod files;
#[cfg(test)]
mod tests;

use crate::cargo::{build, compiler, run as cargo_run, topology};
use crate::inputs::{self, Env, digest, identity};
use crate::json::Json;
use crate::py;
use crate::{Error, artifacts, field, os_error};
use files::{binary_of, execute, lock, publish, resolved, stamp_path};
use std::fs::File;

pub use files::directory_lock;

/// The seams the warm-path regression replaces; every default is the real behaviour.
pub trait Hooks {
    fn lock(
        &mut self,
        held: &mut Vec<File>,
        directories: &[Vec<u8>],
    ) -> Result<Vec<Vec<u8>>, Error> {
        lock(held, directories)
    }

    fn topology(&mut self, root: &[u8], environment: &Env) -> Result<Vec<Vec<u8>>, Error> {
        topology(root, environment)
    }

    fn current(&mut self, saved: &Json, root: &[u8], tool: &str, environment: &Env) -> bool {
        inputs::current(saved, root, tool, environment)
    }

    fn read_json(&mut self, path: &[u8]) -> Json {
        inputs::read_json(path)
    }

    fn execute(&mut self, binary: &[u8], arguments: &[Vec<u8>]) -> Error {
        execute(binary, arguments)
    }

    fn validate(
        &mut self,
        root: &[u8],
        tool: &str,
        environment: &Env,
        held: &mut Vec<File>,
    ) -> Result<Vec<u8>, Error>
    where
        Self: Sized,
    {
        validate(self, root, tool, environment, held)
    }
}

struct Real;

impl Hooks for Real {}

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

fn validate<H: Hooks>(
    hooks: &mut H,
    root: &[u8],
    tool: &str,
    environment: &Env,
    held: &mut Vec<File>,
) -> Result<Vec<u8>, Error> {
    let selected = selection(root, environment)?;
    let directories = hooks.topology(root, environment)?;
    let locked = hooks.lock(held, &directories)?;
    require_selection(root, environment, &selected, &directories, &locked)?;
    let location = stamp_path(&directories[0], root, tool);
    let saved = hooks.read_json(&location);
    if hooks.current(&saved, root, tool, environment) {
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
            cargo_run(root, environment, &arguments, false)?;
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
        if hooks.topology(root, environment)? != directories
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

/// The cached tool: one full check under the target locks, else validate and rebuild.
fn launch<H: Hooks>(
    hooks: &mut H,
    root: &[u8],
    tool: &str,
    environment: &Env,
    arguments: &[Vec<u8>],
) -> Result<std::convert::Infallible, Error> {
    let location = stamp_path(&inputs::target_hint(root, environment), root, tool);
    let saved = hooks.read_json(&location);
    if inputs::valid_header(&saved, root, tool, environment) {
        let mut held = Vec::new();
        let directories = ["target", "build_directory"].map(|key| {
            saved
                .get(key)
                .and_then(Json::as_bytes)
                .unwrap_or_default()
                .to_vec()
        });
        let locked = hooks.lock(&mut held, &directories)?;
        if hooks.current(&saved, root, tool, environment) && resolved(&directories)? == locked {
            return Err(hooks.execute(binary_of(&saved), arguments));
        }
    }
    for _attempt in 0..3 {
        let mut held = Vec::new();
        match hooks.validate(root, tool, environment, &mut held) {
            // The lock descriptors close on successful exec, after the executable is opened.
            Ok(binary) => return Err(hooks.execute(&binary, arguments)),
            Err(Error::Changed) => {}
            Err(error) => return Err(error),
        }
    }
    Err(Error::Fail(
        "launcher inputs changed during validation; try again".into(),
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
    launch(&mut Real, &root, &tool, &environment, arguments)
}
