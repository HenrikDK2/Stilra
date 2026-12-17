//! `hook-bash`: Claude Code PreToolUse hook for Bash. Heavy commands run in the background,
//! no sleep polling, no raw code reads, quieter rewrites. Exit 2 blocks; anything else allows.

use super::hook_bash_rules::{bare_cargo, heavy, limits_jobs, poll_loop, sleeps_over};
use super::hook_fix::{fix_command, q_wrap, updated};
use super::hook_io::{Outcome, cwd_of, serve, truthy};
use super::hook_raw::{RAW_MSG, raw_read_in};
use crate::common::json::Json;
use crate::common::rx::re;
use crate::common::shlex;
use std::io::Read;
use std::path::Path;
use std::process::ExitCode;

pub const HEAVY_MSG: &str = "Heavy command: rerun with run_in_background: true wrapped as \
`tools/scripts/dev/q -s CMD` and continue other work. The completion \
notice then carries only the exit code, the last 5 lines and the log path; \
never cat or Monitor the whole log.";
pub const READ_MSG: &str = "File has over 400 lines: don't read it whole. Use the Read tool with offset/limit, \
the Grep tool, `just section FILE HEADING` or `just ctx show ...`.";
pub const SLEEP_MSG: &str = "Don't poll with sleep: use run_in_background or the Monitor tool \
and wait for the notification.";
pub const DEV_MSG: &str = "Run cargo through the Nix dev shell: tools/scripts/dev/dev cargo ... \
(pinned rustc and Mesa; host toolchains fail Vulkan fixture boot).";
pub const JOBS_MSG: &str = "Builds always use all cores; do not limit jobs.";
pub const LIMIT: usize = 400;
const QUIET_CMDS: &[&str] = &["grep", "rg", "find", "python3", "python", "for", "while"];
const QUIET: &[&str] = &[
    "--full",
    "--stat",
    "--shortstat",
    "--numstat",
    "--name-only",
    "--name-status",
    "--summary",
    "--check",
    "--quiet",
    "-q",
    "-s",
    "--exit-code",
    "--no-patch",
    "--",
];
const SPLIT: &str = r"&&|\|\||[;|\n&]";
const SHELL_META: &str = r"[|;&<>`$()\n]|&&";

fn split(command: &str) -> Vec<&str> {
    re(SPLIT).split(command).collect()
}

pub fn line_count(path: &str, cwd: &Path) -> usize {
    let path = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            std::env::var("HOME").map_or_else(|_| path.to_string(), |home| format!("{home}{rest}"))
        }
        _ => path.to_string(),
    };

    let Ok(mut file) = std::fs::File::open(cwd.join(path)) else {
        return 0;
    };
    let mut buf = [0u8; 65536];
    let (mut lines, mut last) = (0, b'\n');

    while let Ok(n) = file.read(&mut buf) {
        if n == 0 {
            break;
        }

        lines += buf[..n].iter().filter(|b| **b == b'\n').count();
        last = buf[n - 1];
    }

    lines + usize::from(last != b'\n')
}

/// `cat FILE` or `sed -n 'p'/'1,$p' FILE` on a file over `LIMIT` lines.
pub fn whole_read(segment: &str, cwd: &Path) -> bool {
    let Some(toks) = shlex::split_strict(segment) else {
        return false;
    };

    if toks.is_empty() || segment.contains('<') {
        return false;
    }

    let args: Vec<&String> = toks[1..].iter().filter(|t| !t.starts_with('-')).collect();

    match toks[0].as_str() {
        "cat" => args.iter().any(|f| line_count(f, cwd) > LIMIT),
        "sed" if toks.iter().any(|t| t == "-n") => {
            let print = args
                .first()
                .is_some_and(|a| re(r"^(?:1,\$|\d+,\$|)p$").is_match(&a.replace(' ', "")));

            args.len() >= 2 && print && args[1..].iter().any(|f| line_count(f, cwd) > LIMIT)
        }
        _ => false,
    }
}

/// The reason to block `command`, or `None` to allow it.
#[cfg(test)]
pub fn verdict(command: &str, background: bool, cwd: &Path, in_dev_env: bool) -> Option<String> {
    raw_verdict(command, background, cwd).or_else(|| other_verdict(command, background, in_dev_env))
}

/// Raw reads and whole reads: a denial only when `fix_command` cannot rewrite them.
pub fn raw_verdict(command: &str, background: bool, cwd: &Path) -> Option<String> {
    if raw_read_in(command) {
        return Some(RAW_MSG.to_string());
    }

    let piped = re(r"\|\s*(head|tail|wc|grep|rg|sed|awk)\b").is_match(command);

    (!background && !piped && split(command).iter().any(|s| whole_read(s, cwd)))
        .then(|| READ_MSG.to_string())
}

/// Job limits, bare cargo, sleep polling and heavy commands: never rewritable.
pub fn other_verdict(command: &str, background: bool, in_dev_env: bool) -> Option<String> {
    let segments = split(command);

    if segments.iter().any(|s| limits_jobs(s)) {
        return Some(JOBS_MSG.to_string());
    }

    if segments.iter().any(|s| bare_cargo(s, in_dev_env)) {
        return Some(DEV_MSG.to_string());
    }

    if background {
        return None;
    }

    if sleeps_over(command, 10.0) || poll_loop(command) {
        return Some(SLEEP_MSG.to_string());
    }

    let parts: Vec<&str> = segments
        .iter()
        .copied()
        .filter(|s| !s.trim().is_empty())
        .collect();
    let hv = parts.iter().find(|s| heavy(s))?;

    if parts.len() > 1 {
        return Some(format!(
            "Heavy segment `{}` in a compound command: nothing in this command ran; \
run the light parts separately and the heavy part with run_in_background. {HEAVY_MSG}",
            hv.trim()
        ));
    }

    Some(HEAVY_MSG.to_string())
}

fn quote_all<'a>(tokens: impl IntoIterator<Item = &'a String>) -> String {
    tokens
        .into_iter()
        .map(|t| shlex::quote(t))
        .collect::<Vec<_>>()
        .join(" ")
}

fn rewrite_git(toks: &[String], cwd: &Path) -> Option<String> {
    let (sub, args) = (toks[1].as_str(), &toks[2..]);

    if sub == "fetch" && !args.iter().any(|a| a == "-q" || a == "--quiet") {
        let mut all = vec![toks[0].clone(), sub.to_string(), "-q".to_string()];
        all.extend(args.iter().cloned());

        return Some(quote_all(&all));
    }

    if sub != "show" && sub != "diff" {
        return None;
    }

    if args
        .iter()
        .any(|a| QUIET.contains(&a.as_str()) || a.starts_with("--stat"))
    {
        return None;
    }

    if args
        .iter()
        .any(|a| !a.starts_with('-') && (a.contains(':') || cwd.join(a).exists()))
    {
        return None;
    }

    let q = quote_all(args);

    Some(format!(
        "git {sub} --stat {q}; git {sub} {q} | head -200; \
echo '[hook] output capped at 200 lines; pass --full or a path for more'"
    ))
}

/// A quieter equivalent command, or `None` to leave it alone.
pub fn rewrite(command: &str, cwd: &Path, background: bool) -> Option<String> {
    if background || command.contains("tools/scripts/dev/q") {
        return None;
    }

    let meta = re(SHELL_META);

    if let Some(toks) = shlex::split_strict(command).filter(|t| t.len() >= 2 && t[0] == "git") {
        return if meta.is_match(command) {
            None
        } else {
            rewrite_git(&toks, cwd)
        };
    }

    if meta.is_match(&command.replace("2>&1", ""))
        && !command.starts_with("for ")
        && !command.starts_with("while ")
    {
        return None;
    }

    let first = command.split_whitespace().next()?;

    QUIET_CMDS.contains(&first).then(|| q_wrap(command))
}

/// The hook's full response for one stdin document.
pub fn respond(input: &str, in_dev_env: bool) -> Outcome {
    let Ok(data) = Json::parse(input) else {
        return Outcome::allow();
    };

    if data.get("tool_name").as_str() != Some("Bash") {
        return Outcome::allow();
    }

    let tool_input = data.get("tool_input");
    let command = tool_input.get("command").as_str().unwrap_or("");
    let background = truthy(tool_input.get("run_in_background"));
    let cwd = cwd_of(&data);

    if let Some(reason) = other_verdict(command, background, in_dev_env) {
        return Outcome::block(&reason);
    }

    if let Some(reason) = raw_verdict(command, background, &cwd) {
        return fix_command(tool_input, &cwd).unwrap_or_else(|| Outcome::block(&reason));
    }

    match rewrite(command, &cwd, background) {
        Some(new) => updated(
            tool_input,
            vec![("command", Json::Str(new))],
            "command rewritten to a quieter equivalent.",
        ),
        None => Outcome::allow(),
    }
}

pub fn run(_args: &[String]) -> ExitCode {
    let in_dev_env = std::env::var_os("STILRA_DEV_ENV").is_some_and(|v| !v.is_empty());

    serve(|input| respond(input, in_dev_env))
}
