//! Cargo and compiler queries, run from the repository root with the validated environment.

use crate::inputs::Env;
use crate::json::Json;
use crate::py::{self, join1};
use crate::{Error, field, os_error};
use std::ffi::OsStr;
use std::os::fd::AsFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};

/// Run `arguments`; a failing status becomes the launcher's exit status (signals as 128+N).
pub fn run(
    root: &[u8],
    environment: &Env,
    arguments: &[&str],
    capture: bool,
) -> Result<String, Error> {
    let mut command = Command::new(arguments[0]);
    command
        .args(&arguments[1..])
        .current_dir(py::path(root))
        .env_clear()
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit());
    for (name, value) in &environment.0 {
        command.env(OsStr::from_bytes(name), OsStr::from_bytes(value));
    }
    if capture {
        command.stdout(Stdio::piped());
    } else {
        let stderr = std::io::stderr()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|error| os_error(&error, b"<stderr>"))?;
        command.stdout(Stdio::from(stderr));
    }
    let output = command
        .output()
        .map_err(|error| os_error(&error, arguments[0].as_bytes()))?;
    if let Some(signal) = output.status.signal() {
        return Err(Error::Exit(128 + signal));
    }
    match output.status.code() {
        Some(0) => {}
        Some(code) => return Err(Error::Exit(code)),
        None => return Err(Error::Exit(1)),
    }
    let text = String::from_utf8(output.stdout)
        .map_err(|_| Error::Fail(format!("{}: output is not UTF-8", arguments[0])))?;
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// `shutil.which(name, path=PATH)`.
fn which(name: &str, environment: &Env) -> Option<Vec<u8>> {
    let path = environment.get("PATH").unwrap_or(b"/bin:/usr/bin");
    if path.is_empty() {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    for directory in path.split(|byte| *byte == b':') {
        if !seen.insert(directory) {
            continue;
        }
        let candidate = join1(directory, name);
        if py::exists(&candidate) && crate::sys::executable(&candidate) && !py::isdir(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// The compiler Cargo will run, or `null` when it is redirected or its parts disagree.
pub fn compiler(root: &[u8], environment: &Env) -> Result<Json, Error> {
    let selectors = crate::inputs::selectors(root, environment)
        .map_err(|error| Error::Fail(error.to_string()))?;
    if !crate::graph::default_compiler(environment, &selectors)? {
        return Ok(Json::Null);
    }
    let queries: [&[&str]; 3] = [
        &["rustc", "-Vv"],
        &["cargo", "-V"],
        &["rustc", "--print", "sysroot"],
    ];
    let results = std::thread::scope(|scope| {
        let handles = queries.map(|query| scope.spawn(move || run(root, environment, query, true)));
        handles.map(|handle| handle.join().unwrap_or(Err(Error::Exit(1))))
    });
    let mut outputs = Vec::new();
    for result in results {
        outputs.push(result?);
    }
    let release = outputs[0]
        .lines()
        .find_map(|line| line.strip_prefix("release: "))
        .unwrap_or_default();
    let cargo = outputs[1]
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| Error::Fail("list index out of range".into()))?;
    if cargo != release {
        return Ok(Json::Null);
    }
    let sysroot = outputs[2].trim().as_bytes().to_vec();
    let found = ["cargo", "rustc"]
        .iter()
        .filter_map(|name| which(name, environment));
    let bundled = ["cargo", "rustc"]
        .iter()
        .map(|name| py::join(&sysroot, &[b"bin", name.as_bytes()]));
    let mut executables: Vec<Vec<u8>> = found
        .chain(bundled)
        .filter(|path| py::isfile(path))
        .collect();
    crate::json::py_sort(&mut executables);
    executables.dedup();
    let mut value = Json::obj();
    value.set("version", Json::str(release));
    value.set("sysroot", Json::Str(sysroot));
    value.set("executables", Json::strs(executables));
    Ok(value)
}

/// A reused host unit can require a package clean after nextest has released Cargo's lock.
pub const HOST_PROFILE: &str = "stilra-host";

/// Never let an empty package list turn a targeted repair into a profile-wide clean.
pub fn clean(root: &[u8], environment: &Env, packages: &[String]) -> Result<(), Error> {
    if packages.is_empty() {
        return Ok(());
    }

    let mut args = vec![
        "cargo",
        "clean",
        "--quiet",
        "--locked",
        "--profile",
        HOST_PROFILE,
    ];
    args.extend(packages.iter().flat_map(|name| ["-p", name.as_str()]));
    run(root, environment, &args, false).map(drop)
}

#[test]
fn empty_repair_skips_cargo_even_without_a_workspace() {
    clean(b"/no-such-workspace", &Env(Vec::new()), &[]).unwrap();
}

/// Build the tool's own binary, not the fixture binaries its package also declares: those are
/// units the fast path does not know. Returns the executable and every `compiler-artifact` message.
pub fn build(root: &[u8], tool: &str, environment: &Env) -> Result<(Vec<u8>, Vec<Json>), Error> {
    let package = format!("stilra-{tool}");
    let arguments = [
        "cargo",
        "build",
        "--quiet",
        "--locked",
        "-p",
        &package,
        "--profile",
        HOST_PROFILE,
        "--bin",
        &package,
        "--message-format=json-render-diagnostics",
    ];
    let output = run(root, environment, &arguments, true)?;
    let mut artifacts = Vec::new();
    for line in output.lines() {
        let Ok(message) = crate::json::parse(line.as_bytes()) else {
            eprintln!("{line}");
            continue;
        };
        if !message.is_obj() {
            return Err(Error::Fail("unexpected Cargo message".into()));
        }
        if message.get("reason") == Some(&Json::str("compiler-artifact")) {
            artifacts.push(message);
        }
    }
    let mut selected = Vec::new();
    for item in &artifacts {
        let executable = item.get("executable").filter(|value| value.truthy());
        if *field(field(item, "target")?, "name")? == Json::str(&package)
            && let Some(executable) = executable
        {
            selected.push(
                executable
                    .as_bytes()
                    .ok_or_else(|| Error::Fail("unexpected Cargo executable".into()))?,
            );
        }
    }
    if selected.len() != 1 {
        return Err(Error::Fail(
            "Cargo must select exactly one executable for this host tool".into(),
        ));
    }
    Ok((selected[0].to_vec(), artifacts))
}

/// Cargo's `[target_directory, build_directory]`.
pub fn topology(root: &[u8], environment: &Env) -> Result<Vec<Vec<u8>>, Error> {
    let arguments = [
        "cargo",
        "metadata",
        "--quiet",
        "--locked",
        "--no-deps",
        "--format-version=1",
    ];
    let output = run(root, environment, &arguments, true)?;
    let metadata = crate::json::parse(output.as_bytes()).map_err(Error::Fail)?;
    if !metadata.get("build_directory").is_some_and(Json::truthy) {
        return Err(Error::Fail(
            "Cargo did not report its build directory; use the pinned toolchain".into(),
        ));
    }
    let path = |key: &str| -> Result<Vec<u8>, Error> {
        field(&metadata, key)?
            .as_bytes()
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Error::Fail(format!("'{key}'")))
    };
    Ok(vec![path("target_directory")?, path("build_directory")?])
}
