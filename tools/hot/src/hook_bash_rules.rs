//! Bash hook rules: heavy commands, bare cargo, job limits and sleep polling.

use super::hook_raw::is_assignment;
use crate::common::rx::re;

const HEAVY_CRATES: &[&str] = &["wm", "stilra-wm", "stilra-bench"];
const CARGO_HEAVY: &[&str] = &[
    "build", "b", "test", "t", "nextest", "clippy", "check", "c", "bench",
];
const CARGO_FLAGS: &[&str] = &[
    "--workspace",
    "--all",
    "--release",
    "--timings",
    "--profile",
];
const WRAPPERS: &[&str] = &["time", "nice", "env", "exec", "command", "sudo"];
const LIMIT_VARS: &[&str] = &[
    "CARGO_BUILD_JOBS",
    "NEXTEST_TEST_THREADS",
    "RUST_TEST_THREADS",
];

fn is_dev(token: &str) -> bool {
    token.ends_with("tools/scripts/dev/dev") || token == "dev"
}

fn base(token: &str) -> &str {
    token.rsplit('/').next().unwrap_or(token)
}

/// Seconds a `sleep` argument list waits.
pub fn sleep_seconds(args: &str) -> f64 {
    let mut total = 0.0;

    for word in args.split_whitespace() {
        if let Some(c) = re(r"^(\d+(?:\.\d+)?)([smhd]?)$").captures(word) {
            let unit = match &c[2] {
                "m" => 60.0,
                "h" => 3600.0,
                "d" => 86400.0,
                _ => 1.0,
            };
            total += c[1].parse::<f64>().unwrap_or(0.0) * unit;
        } else if word == "infinity" {
            return f64::INFINITY;
        }
    }

    total
}

/// Every `sleep N` of the command waits at most `limit` seconds.
pub fn sleeps_over(command: &str, limit: f64) -> bool {
    re(r"(?:^|[\s;&|(])sleep\s+([^;&|\n)]+)")
        .captures_iter(command)
        .any(|c| sleep_seconds(&c[1]) > limit)
}

pub fn poll_loop(command: &str) -> bool {
    re(r"(?s)\b(while|until)\b.*\bsleep\b").is_match(command)
}

/// Command words without leading assignments, wrappers and the dev launcher.
fn words(segment: &str) -> Vec<&str> {
    let mut toks: Vec<&str> = segment.split_whitespace().collect();

    while toks
        .first()
        .is_some_and(|t| is_assignment(t) || WRAPPERS.contains(t) || is_dev(t))
    {
        toks.remove(0);
    }

    toks
}

fn heavy_cargo(toks: &[&str]) -> bool {
    let rest: Vec<&str> = toks[1..]
        .iter()
        .copied()
        .filter(|t| !t.starts_with('+'))
        .collect();

    if rest.first().is_none_or(|sub| !CARGO_HEAVY.contains(sub)) {
        return false;
    }

    let args = &rest[1..];

    if args
        .iter()
        .any(|a| CARGO_FLAGS.contains(a) || a.starts_with("--profile="))
    {
        return true;
    }

    let mut pkgs = Vec::new();

    for (i, a) in args.iter().enumerate() {
        if (*a == "-p" || *a == "--package") && i + 1 < args.len() {
            pkgs.push(args[i + 1]);
        } else if let Some(name) = a.strip_prefix("--package=") {
            pkgs.push(name);
        } else if a.starts_with("-p") && a.len() > 2 {
            pkgs.push(&a[2..]);
        }
    }

    pkgs.is_empty() || pkgs.iter().any(|p| HEAVY_CRATES.contains(p))
}

/// A long build, test or stress segment that must run in the background.
pub fn heavy(segment: &str) -> bool {
    let toks = words(segment);

    if toks.len() < 2 {
        return false;
    }

    match base(toks[0]) {
        "cargo" => heavy_cargo(&toks),
        "just" => {
            let name = toks[1..]
                .iter()
                .find(|t| !t.starts_with('-'))
                .unwrap_or(&"");
            matches!(*name, "stress" | "session") || name.starts_with("bench-")
        }
        "nix" => toks[1] == "build" || toks[1..].starts_with(&["flake", "check"]),
        _ => false,
    }
}

/// A cargo build/test/clippy run with no dev wrapper, outside the dev shell.
pub fn bare_cargo(segment: &str, in_dev_env: bool) -> bool {
    if in_dev_env {
        return false;
    }

    let mut toks: Vec<&str> = segment.split_whitespace().collect();

    while toks
        .first()
        .is_some_and(|t| is_assignment(t) || WRAPPERS.contains(t))
    {
        toks.remove(0);
    }

    if toks.len() < 2 || base(toks[0]) != "cargo" {
        return false;
    }

    let rest: Vec<&str> = toks[1..]
        .iter()
        .copied()
        .filter(|t| !t.starts_with('+'))
        .collect();

    rest.first()
        .is_some_and(|s| CARGO_HEAVY.contains(s) || s.ends_with("-test") || s.ends_with("-build"))
}

/// A segment that sets a job or test-thread limit, or passes -j N / --jobs N to cargo or just.
pub fn limits_jobs(segment: &str) -> bool {
    let toks: Vec<&str> = segment.split_whitespace().collect();

    for (i, t) in toks.iter().enumerate() {
        let (name, value) = t.split_once('=').unwrap_or((t, ""));

        if is_assignment(t) {
            let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());

            if LIMIT_VARS.contains(&name) && (name == "CARGO_BUILD_JOBS" || digits) {
                return true;
            }
        } else if *t != "export" && !WRAPPERS.contains(t) && !is_dev(t) {
            return matches!(base(t), "cargo" | "just") && jobs_flag(&toks[i + 1..]);
        }
    }

    false
}

fn jobs_flag(args: &[&str]) -> bool {
    args.iter().enumerate().any(|(j, a)| {
        re(r"^(?:--jobs=|-j)\d+$").is_match(a)
            || ((*a == "-j" || *a == "--jobs")
                && args
                    .get(j + 1)
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    })
}
