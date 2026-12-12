//! `watch [--all] [BRANCH...]`: one-call watchdog sweep, one line per live worker branch.
//!
//! Fetches origin once. Without arguments the `origin/*` branches ahead of `origin/main` and not
//! yet merged (patch-equivalent) are listed when the handoff Workers section names them or the tip
//! is under 3 h old; `--all` lists every unmerged branch. Lines are at most 160 B: tip sha,
//! commits ahead, tip age, state, diffstat summary and tip subject. A last line shows the queue.

use super::lead_git::quiet;
use super::orch::ago;
use super::orch_observe;
use super::orch_observe::parse_status;
use super::util;
use crate::common::{json::Json, repo};
use regex_lite::Regex;
use std::fs;
use std::process::ExitCode;

const IDLE_SECONDS: i64 = 30 * 60;
const RECENT_SECONDS: i64 = 3 * 3600;
const LINE_BYTES: usize = 160;

fn git(args: &[&str]) -> String {
    quiet(repo::root(), args)
}

fn now() -> i64 {
    i64::try_from(util::now()).unwrap_or(i64::MAX)
}

fn clip(text: &str) -> String {
    text.chars().take(LINE_BYTES).collect()
}

/// origin branches (without prefix) ahead of main and not patch-equivalent to it.
fn live_branches() -> Vec<String> {
    let names = git(&[
        "for-each-ref",
        "--format=%(refname:strip=3)",
        "refs/remotes/origin",
    ]);

    names
        .split_whitespace()
        .filter(|name| !["main", "HEAD"].contains(name))
        .filter(|name| {
            git(&[
                "rev-list",
                "--count",
                &format!("origin/main..origin/{name}"),
            ]) != "0"
        })
        .filter(|name| git(&["cherry", "origin/main", &format!("origin/{name}")]).contains('+'))
        .map(str::to_string)
        .collect()
}

/// `Worker-Status` trailer, else the legacy body markers; a done tip with a failing gate reads
/// `done GATE-FAIL`.
fn state(body: &str, seconds: i64) -> String {
    let found = parse_status(body);
    let status = found.status.as_deref();

    if status == Some("done") && !found.failed.is_empty() {
        return "done GATE-FAIL".to_string();
    }

    match status {
        Some(declared @ ("blocked" | "waiting" | "done")) => declared.to_string(),
        _ if seconds > IDLE_SECONDS => "idle?".to_string(),
        _ => "working".to_string(),
    }
}

fn stat_summary(range: &str) -> String {
    let raw = git(&["diff", "--shortstat", range]);

    let stat = if raw.is_empty() {
        "no diff".to_string()
    } else {
        raw
    };

    stat.trim()
        .replace(" files changed", "f")
        .replace(" file changed", "f")
        .replace(" insertions(+)", "+")
        .replace(" insertion(+)", "+")
        .replace(" deletions(-)", "-")
        .replace(" deletion(-)", "-")
}

fn line(name: &str, tasks: &Json) -> String {
    let reference = format!("origin/{name}");
    let task_base = orch_observe::task_base_for_branch(name, tasks);
    let base_ref = orch_observe::resolve_base(task_base.as_deref());
    let ahead = git(&["rev-list", "--count", &format!("{base_ref}..{reference}")]);
    let tip = git(&["log", "-1", "--format=%h%x00%ct%x00%s%x00%b", &reference]);
    let parts: Vec<&str> = tip.split('\0').collect();

    let [sha, stamp, subject, body] = parts.as_slice() else {
        return format!("{name}: unreadable");
    };

    let seconds = (now() - stamp.parse::<i64>().unwrap_or(0)).max(0);
    let status = state(body, seconds);

    let flag =
        if status == "done" && orch_observe::conflicts_base(repo::root(), &base_ref, &reference) {
            " CONFLICT"
        } else {
            ""
        };
    let head = format!(
        "{name} {sha} +{ahead} {} {status}{flag} | {} | ",
        ago(seconds),
        stat_summary(&format!("{base_ref}...{reference}"))
    );

    clip(&format!("{head}{subject}"))
}

/// `worker/<name>` branches mentioned in the handoff Workers section.
fn named() -> Vec<String> {
    let Ok(text) = fs::read_to_string(repo::root().join(".agents/lead-handoff.md")) else {
        return Vec::new();
    };

    let after = text
        .split_once("## Workers")
        .map_or(text.as_str(), |(_, rest)| rest);
    let section = after.split("\n## ").next().unwrap_or("");
    let pattern = Regex::new(r"worker/[\w.-]+").expect("worker pattern");

    pattern
        .find_iter(section)
        .map(|hit| hit.as_str().to_string())
        .collect()
}

fn tip_seconds(name: &str) -> i64 {
    now()
        - git(&["log", "-1", "--format=%ct", &format!("origin/{name}")])
            .parse::<i64>()
            .unwrap_or(0)
}

/// One line for the persistent merge queue, empty when it is empty.
fn queue_line() -> String {
    let text = fs::read_to_string(repo::root().join(".target/lead/queue.json")).unwrap_or_default();
    let entries = Json::parse(&text).unwrap_or(Json::Null);
    let live: Vec<String> = entries
        .items()
        .iter()
        .filter(|e| ["pending", "running"].contains(&e.get("state").as_str().unwrap_or("")))
        .map(|e| {
            format!(
                "{}:{}",
                e.get("tag").as_str().unwrap_or(""),
                e.get("state").as_str().unwrap_or("")
            )
        })
        .collect();

    if live.is_empty() {
        String::new()
    } else {
        clip(&format!("merge queue: {}", live.join(" ")))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let everything = args.iter().any(|arg| arg == "--all");
    let given: Vec<&String> = args.iter().filter(|arg| *arg != "--all").collect();
    git(&["fetch", "--quiet", "--prune", "origin"]);

    let names: Vec<String> = if given.is_empty() {
        let live = live_branches();
        let listed = if everything { Vec::new() } else { named() };

        live.into_iter()
            .filter(|n| everything || listed.contains(n) || tip_seconds(n) < RECENT_SECONDS)
            .collect()
    } else {
        given.iter().map(|name| (*name).clone()).collect()
    };

    let tasks = orch_observe::load_tasks(repo::root());

    for name in &names {
        println!(
            "{}",
            line(name.strip_prefix("origin/").unwrap_or(name), &tasks)
        );
    }

    if names.is_empty() {
        println!("no live worker branches (--all lists stale ones)");
    }

    let queued = queue_line();

    if !queued.is_empty() {
        println!("{queued}");
    }

    ExitCode::SUCCESS
}
