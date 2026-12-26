//! Guest preconditions, repository preparation and shell-seed checks of the stress run.

use super::timing::phase;
use crate::ensure;
use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use stilra_tool_common::Result;

/// Run a command and return its trimmed output; failure carries its standard error.
pub fn command(program: &str, args: &[&str], cwd: Option<&Path>) -> Result<String> {
    let mut process = Command::new(program);
    process.args(args).stderr(Stdio::inherit());

    if let Some(dir) = cwd {
        process.current_dir(dir);
    }

    let done = process
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    ensure!(
        done.status.success(),
        "{program} {args:?} failed: {}",
        done.status
    );

    Ok(String::from_utf8_lossy(&done.stdout).trim().to_string())
}

/// CPU numbers of a `Cpus_allowed_list` value such as `0,2-3`.
pub fn parse_cpus(list: &str) -> Result<Vec<u32>> {
    let mut cpus = Vec::new();

    for part in list.trim().split(',') {
        let bounds: Vec<&str> = part.split('-').collect();
        let number = |text: &str| {
            text.parse::<u32>()
                .map_err(|_| format!("bad cpu list {list:?}"))
        };

        match bounds[..] {
            [one] => cpus.push(number(one)?),
            [low, high] => cpus.extend(number(low)?..=number(high)?),
            _ => return Err(format!("bad cpu list {list:?}")),
        }
    }

    Ok(cpus)
}

/// The ordinary unprivileged four-core, offline sandbox the stress test needs.
pub fn check_sandbox() -> Result<()> {
    let uid = std::fs::metadata("/proc/self")
        .map_err(|error| error.to_string())?
        .uid();
    ensure!(uid != 0, "exercise the ordinary unprivileged sandbox");
    ensure!(
        ["WM_BENCH_SLOT", "WM_BENCH_SLOT_ACTIVE"]
            .iter()
            .all(|name| std::env::var_os(name).is_none()),
        "bench slot variables are set"
    );
    let status = std::fs::read_to_string("/proc/self/status").map_err(|error| error.to_string())?;
    let allowed = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .ok_or("no Cpus_allowed_list")?;
    let mut siblings = BTreeSet::new();

    for cpu in parse_cpus(allowed)? {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/topology/thread_siblings_list");
        siblings.insert(
            std::fs::read_to_string(&path)
                .map_err(|error| format!("{path}: {error}"))?
                .trim()
                .to_string(),
        );
    }

    ensure!(
        siblings.len() == 4
            && siblings
                .iter()
                .all(|core| !core.is_empty() && core.bytes().all(|b| b.is_ascii_digit())),
        "cores {siblings:?}"
    );
    let nets: BTreeSet<String> = std::fs::read_dir("/sys/class/net")
        .map_err(|error| error.to_string())?
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    ensure!(
        nets == BTreeSet::from(["lo".to_string()]),
        "network interfaces {nets:?}"
    );

    Ok(())
}

pub fn prepare_repository(
    seed: &Path,
    origin: &Path,
    repository: &Path,
    results: &Path,
) -> Result<()> {
    phase(results, "prepare-repository", None, || {
        let (origin_text, repository_text) =
            (origin.to_string_lossy(), repository.to_string_lossy());
        command("git", &["init", "--bare", &origin_text], None)?;
        let bundle = seed.join("repository.bundle");
        let fetch = [
            "-C",
            &origin_text,
            "fetch",
            &bundle.to_string_lossy(),
            "refs/remotes/origin/main:refs/heads/main",
            "HEAD:refs/heads/head",
        ];
        command("git", &fetch, None)?;
        command(
            "git",
            &["clone", "--branch", "head", &origin_text, &repository_text],
            None,
        )?;
        let expected =
            std::fs::read_to_string(seed.join("head")).map_err(|error| error.to_string())?;
        let head = command("git", &["rev-parse", "HEAD"], Some(repository))?;
        ensure!(
            head == expected.trim(),
            "cloned {head}, expected {}",
            expected.trim()
        );

        Ok(())
    })
}

pub fn verify_shell_seed(seed: &Path, results: &Path) -> Result<()> {
    phase(results, "verify-shell-seed", None, || {
        let mut paths = BTreeSet::new();

        for selected in ["main", "head"] {
            let text = std::fs::read_to_string(seed.join(format!("bash-{selected}")))
                .map_err(|error| error.to_string())?;
            let outputs: Vec<&str> = text.lines().collect();
            let in_store = outputs
                .iter()
                .all(|path| Path::new(path).parent() == Some(Path::new("/nix/store")));
            ensure!(!outputs.is_empty() && in_store, "shell outputs {outputs:?}");
            ensure!(
                outputs
                    .iter()
                    .any(|path| Path::new(path).join("bin/bash").is_file()),
                "no bash in {outputs:?}"
            );
            paths.extend(outputs.iter().map(|path| path.to_string()));
        }

        let sorted: Vec<&str> = paths.iter().map(String::as_str).collect();
        let query = [&["--query", "--requisites"][..], &sorted].concat();
        let closure = command("nix-store", &query, None)?;
        let closure: Vec<&str> = closure.lines().collect();
        ensure!(!closure.is_empty(), "empty closure for {paths:?}");
        command(
            "nix-store",
            &[&["--verify-path"][..], &closure].concat(),
            None,
        )?;
        let shown: Vec<String> = sorted.iter().map(|path| format!("'{path}'")).collect();
        println!(
            "stress-vm: verified interactive shells [{}]; {} paths",
            shown.join(", "),
            closure.len()
        );

        Ok(())
    })
}

pub fn directories() -> Result<(PathBuf, PathBuf)> {
    let home = PathBuf::from(std::env::var("HOME").map_err(|_| "HOME is not set")?);

    Ok((home.join("origin.git"), home.join("repository")))
}
