//! `dev [--root ROOT] [CMD...]`: run CMD inside the Nix dev shell without evaluating the flake per
//! call. `tools/scripts/dev/dev` is the wrapper that passes its checkout as ROOT.
//!
//! The first call (or any call after flake.nix, flake.lock, nix/ or mold-linker change) runs
//! `nix print-dev-env` once into .target/dev-env/<key>.sh, pinned as a GC root; later calls source
//! that file. Generation, publication and sourcing share one worktree lock. Without Nix, native
//! cloud hosts source `cloud-env`. STILRA_DEV_REFRESH=1 forces regeneration. Without CMD it prints
//! the environment file path.

use super::dev_run::{exec, run_command, which};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// The environment every child process gets, replacing the inherited one.
pub type Env = BTreeMap<OsString, OsString>;

pub fn run(args: &[String]) -> ExitCode {
    match args.first().map(String::as_str) {
        Some("--env0") => return dump_env(),
        Some("--reap") => return super::dev_reap::run(),
        _ => {}
    }
    let (root, command) = match args {
        [flag, root, rest @ ..] if flag == "--root" => (PathBuf::from(root), rest),
        _ => (crate::common::repo::root().to_path_buf(), args),
    };
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    ExitCode::from(main(&root, command))
}

/// Print the environment NUL-separated: how a `bash` that sourced a file hands it back.
fn dump_env() -> ExitCode {
    let mut out = Vec::new();
    for (name, value) in std::env::vars_os() {
        out.extend_from_slice(name.as_bytes());
        out.push(b'=');
        out.extend_from_slice(value.as_bytes());
        out.push(0);
    }
    match std::io::stdout().write_all(&out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn set(env: &Env, name: &str) -> bool {
    env.get(OsStr::new(name))
        .is_some_and(|value| !value.is_empty())
}

fn main(root: &Path, command: &[String]) -> u8 {
    let env: Env = std::env::vars_os().collect();
    let Some(bash) = which(OsStr::new("bash"), &env) else {
        eprintln!("tools/scripts/dev/dev: bash is required");
        return 127;
    };
    // Already in the shell (nix develop, direnv, or this wrapper): just run.
    if set(&env, "STILRA_DEV_ENV") && !command.is_empty() {
        return match shared_cache(&env, command) {
            Ok(mut shell) => {
                restore_pwd(&mut shell, &env);
                run_command(root, &shell, command)
            }
            Err(code) => code,
        };
    }
    if which(OsStr::new("nix"), &env).is_none() {
        return cloud(&bash, env, root, command);
    }
    let origin = std::env::current_dir().unwrap_or_else(|_| root.to_path_buf());
    if let Err(error) = super::shallow_share::share(&root.display().to_string()) {
        eprintln!("shallow-share: {error}");
        return 1;
    }

    let prepared = match super::dev_prepare::prepare(root, &env) {
        Ok(prepared) => prepared,
        Err(super::dev_prepare::Stop::Exit(code)) => return code,
        Err(super::dev_prepare::Stop::Develop) => {
            if command.is_empty() {
                return 1;
            }
            let _ = std::env::set_current_dir(&origin);
            let mut develop = Command::new("nix");
            develop.arg("develop").arg(root).arg("-c").args(command);
            return exec(develop, &env);
        }
    };
    if command.is_empty() {
        println!("{}", root.join(&prepared.file).display());
        return 0;
    }
    let before = env
        .get(OsStr::new("TMPDIR"))
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| "/tmp".into());
    let code = "set -eo pipefail\nsource \"$1\" >/dev/null";
    let file = OsStr::new(&prepared.file);
    let remembered = super::dev_cache::load(root, &prepared.file, &env);
    let shell = match remembered {
        Some(shell) => shell,
        None => {
            let mut shell = match sourced(&bash, &env, root, code, &[file]) {
                Ok(shell) => shell,
                Err(code) => return code,
            };
            shell.insert("STILRA_DEV_ENV".into(), file.into());
            build_top(&mut shell, &before);
            super::dev_cache::store(root, &prepared.file, &env, &shell);
            shell
        }
    };
    drop(prepared);
    let mut shell = match shared_cache(&shell, command) {
        Ok(shell) => shell,
        Err(code) => return code,
    };
    restore_pwd(&mut shell, &env);
    let _ = std::env::set_current_dir(&origin);
    run_command(root, &shell, command)
}

/// Native cloud hosts without Nix: `cloud-env` provides the toolchain.
fn cloud(bash: &Path, env: Env, root: &Path, command: &[String]) -> u8 {
    let tools = env
        .get(OsStr::new("STILRA_CLOUD_TOOLS"))
        .cloned()
        .unwrap_or_else(|| "/workspace/.stilra-tools".into());
    if !Path::new(&tools).is_dir() {
        eprintln!(
            "Nix missing. For native cloud builds set STILRA_CLOUD_TOOLS to the Rust tools directory."
        );
        return 1;
    }
    let script = root.join("tools/scripts/dev/cloud-env");
    let cwd = std::env::current_dir().unwrap_or_else(|_| root.to_path_buf());
    let code = "set -euo pipefail\nsource \"$1\"";
    let shell = match sourced(bash, &env, &cwd, code, &[script.as_os_str()]) {
        Ok(shell) => shell,
        Err(code) => return code,
    };
    let Some(first) = command.first() else {
        println!("{}", script.display());
        return 0;
    };
    if which(OsStr::new(first), &shell).is_none() {
        eprintln!(
            "{first} missing. Run tools/scripts/dev/cloud-setup or tools/scripts/dev/doctor."
        );
        return 127;
    }

    match shared_cache(&shell, command) {
        Ok(mut shell) => {
            restore_pwd(&mut shell, &env);
            run_command(root, &shell, command)
        }
        Err(code) => code,
    }
}

/// Default to caching registry libraries only for local Nix Cargo commands.
fn shared_cache(env: &Env, command: &[String]) -> Result<Env, u8> {
    let nix_cargo =
        command.first().is_some_and(|cmd| cmd == "cargo") && set(env, "STILRA_CACHE_LINKER");
    let cache_deps = nix_cargo && !set(env, "CI");
    let get = |name: &str| {
        env.get(OsStr::new(name))
            // Even an empty compiler wrapper is an explicit Cargo override.
            .filter(|value| !value.is_empty() || name.contains("RUSTC") || name == "STILRA_SCCACHE")
            .map(|value| value.to_string_lossy().into_owned())
            .or_else(|| (cache_deps && name == "STILRA_SCCACHE").then(|| "deps".into()))
    };
    let jobs = std::thread::available_parallelism().map_or(1, usize::from);
    let mut shell = env.clone();

    for (name, value) in super::shared_cache::settings(&get, jobs) {
        if nix_cargo
            && name == "RUSTC_WRAPPER"
            && value.ends_with("/cache-deps")
            && !Command::new(&value)
                .arg("--check-config")
                .args(command)
                .env_clear()
                .envs(env)
                .status()
                .is_ok_and(|status| status.success())
        {
            continue;
        }

        shell.insert(name.into(), value.into());
    }

    Ok(shell)
}

/// The environment after `bash` runs `code` in `cwd`, read back through `dev --env0`.
/// `/proc/PID/exe` keeps naming this binary while a concurrent build replaces the file.
pub fn sourced(bash: &Path, env: &Env, cwd: &Path, code: &str, args: &[&OsStr]) -> Result<Env, u8> {
    let output = Command::new(bash)
        .arg("-c")
        .arg(format!("{code}\nexec \"$0\" dev --env0"))
        .arg(format!("/proc/{}/exe", std::process::id()))
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .envs(env)
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .stdout(Stdio::piped())
        .output()
        .map_err(|error| {
            eprintln!("tools/scripts/dev/dev: bash: {error}");
            127
        })?;
    if !output.status.success() {
        return Err(super::dev_run::status_code(output.status));
    }
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter_map(|entry| {
            let at = entry.iter().position(|byte| *byte == b'=')?;
            Some((
                OsString::from_vec(entry[..at].to_vec()),
                OsString::from_vec(entry[at + 1..].to_vec()),
            ))
        })
        .collect())
}

/// Keep the caller's `PWD`: the helper shell reported its own directory.
fn restore_pwd(shell: &mut Env, caller: &Env) {
    match caller.get(OsStr::new("PWD")) {
        Some(pwd) => shell.insert("PWD".into(), pwd.clone()),
        None => shell.remove(OsStr::new("PWD")),
    };
}

/// The env file mktemp's /tmp/nix-shell.*; `nix develop` removes it on exit, which exec skips.
fn build_top(shell: &mut Env, before: &OsStr) {
    let Some(top) = shell.get(OsStr::new("NIX_BUILD_TOP")).cloned() else {
        return;
    };
    let name = top.as_bytes().rsplit(|byte| *byte == b'/').next();
    if top.is_empty() || !name.is_some_and(|name| name.starts_with(b"nix-shell.")) {
        return;
    }
    for name in ["NIX_BUILD_TOP", "TMP", "TMPDIR", "TEMP", "TEMPDIR"] {
        shell.insert(name.into(), before.into());
    }
    let _ = std::fs::remove_dir(Path::new(&top));
}
