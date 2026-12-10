//! `start`: the orientation an agent needs at session start, in one short block.

use super::lead_git::{quiet, raw};
use super::util;
use crate::common::finish;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn here() -> &'static Path {
    Path::new(".")
}

fn divergence() -> String {
    let counts = quiet(
        here(),
        &["rev-list", "--left-right", "--count", "main...HEAD"],
    );
    let numbers: Vec<&str> = counts.split_whitespace().collect();

    match numbers.as_slice() {
        [behind, ahead] => format!("{ahead} ahead of main, {behind} behind"),
        _ => "main unknown".to_string(),
    }
}

/// Fast-forward local `main` to origin in a fresh clone, which has no `origin/main` ref.
/// Never moves `main` backwards or off unpushed commits, and leaves a checked-out `main` alone.
fn sync_main() -> Option<String> {
    if quiet(here(), &["branch", "--show-current"]) == "main" {
        return None;
    }

    // A shallow cloud clone stays shallow: full history would cost a long download.
    let shallow = quiet(here(), &["rev-parse", "--is-shallow-repository"]) == "true";
    let mut fetch = vec!["fetch", "-q"];

    if shallow {
        fetch.extend(["--depth", "100"]);
    }

    fetch.extend(["origin", "main"]);

    if !raw(here(), &fetch).status.success() {
        return Some("main fetch failed (offline?); main may be stale".to_string());
    }

    let local = quiet(here(), &["rev-parse", "--verify", "-q", "main"]);
    let tip = quiet(here(), &["rev-parse", "FETCH_HEAD"]);

    if local == tip {
        return None;
    }

    if !local.is_empty()
        && !raw(
            here(),
            &["merge-base", "--is-ancestor", "main", "FETCH_HEAD"],
        )
        .status
        .success()
    {
        return Some("main has commits origin lacks; not moved".to_string());
    }

    quiet(here(), &["branch", "-f", "main", "FETCH_HEAD"]);

    if quiet(here(), &["rev-parse", "main"]) == tip {
        return Some(format!(
            "main set to origin {}",
            tip.chars().take(9).collect::<String>()
        ));
    }

    Some("main not moved (checked out elsewhere?)".to_string())
}

/// Install the repository commit-msg hook (strips attribution lines) when missing or stale.
fn install_commit_msg(root: &str) -> Option<String> {
    let source = Path::new(root).join("scripts/hooks/commit-msg");
    let common = quiet(here(), &["rev-parse", "--git-common-dir"]);
    let common = if common.is_empty() { ".git" } else { &common };
    let target: PathBuf = fs::canonicalize(common)
        .unwrap_or_else(|_| PathBuf::from(common))
        .join("hooks/commit-msg");
    let wanted = fs::read(&source).ok()?;

    if fs::read(&target).is_ok_and(|current| current == wanted) {
        return None;
    }

    fs::create_dir_all(target.parent()?).ok()?;
    fs::write(&target, wanted).ok()?;
    fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).ok()?;

    Some("commit-msg hook installed".to_string())
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(program).is_file()))
}

fn start() {
    let root = quiet(here(), &["rev-parse", "--show-toplevel"]);

    for note in [sync_main(), install_commit_msg(&root)]
        .into_iter()
        .flatten()
    {
        println!("{note}");
    }

    let branch = Some(quiet(here(), &["branch", "--show-current"]))
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| "detached".to_string());
    let status = String::from_utf8_lossy(&raw(here(), &["status", "--short"]).stdout).to_string();
    let dirty: Vec<&str> = status.lines().filter(|line| !line.is_empty()).collect();
    let worktrees = quiet(here(), &["worktree", "list", "--porcelain"])
        .matches("worktree ")
        .count();
    let mut nodes: Vec<String> = fs::read_dir("/dev/dri")
        .map(|dir| {
            dir.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with("renderD"))
                .collect()
        })
        .unwrap_or_default();
    nodes.sort();

    println!("worktree {root} on {branch}, {}", divergence());
    println!("HEAD {}", quiet(here(), &["log", "-1", "--format=%h %s"]));
    println!(
        "main {}",
        quiet(here(), &["log", "-1", "--format=%h %s", "main"])
    );
    let names: Vec<String> = dirty
        .iter()
        .take(8)
        .map(|line| line.chars().skip(3).collect())
        .collect();
    let listed = if dirty.is_empty() {
        String::new()
    } else {
        format!(": {}", names.join(" "))
    };
    println!("dirty {}{listed}", dirty.len());
    println!("worktrees {worktrees}");

    for handoff in quiet(
        here(),
        &[
            "for-each-ref",
            "--format=%(refname:strip=2) %(objectname:short)",
            "refs/handoffs/",
        ],
    )
    .lines()
    {
        println!("pending handoff {handoff}");
    }

    println!("cpus {}", util::format_cpu_list(&util::allowed_cpus()));
    println!(
        "nix {}, render nodes {}",
        if on_path("nix") { "yes" } else { "no" },
        if nodes.is_empty() {
            "none".to_string()
        } else {
            nodes.join(" ")
        }
    );
}

pub fn run(_args: &[String]) -> ExitCode {
    start();

    finish(Ok(()))
}
