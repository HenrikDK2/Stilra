//! `hook-token`: Claude Code token-saving hook (Read, Grep, Agent, Bash PreToolUse; Read/Edit
//! PostToolUse; SessionStart resets). Every refusal is a one-time deny with a cheaper
//! alternative: the identical call repeated right after passes. State lives in the temp dir;
//! any error allows the call. Ideas adapted from nesaminua/claude-code-lsp-enforcement-kit
//! (MIT, (c) its authors): refuse-once big whole-file Read, unchanged re-read dedupe, hints.

use super::hook_fix::{fix_grep, fix_read};
use super::hook_io::{Outcome, cwd_of, field, serve};
use super::hook_recat::fix_repeat_cat;
use super::hook_token_state::{State, state_path};
use crate::common::json::Json;
use crate::common::repo;
use crate::common::rx::re;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const BIG_BYTES: u64 = 12_000;
const MAX_SCAN: u64 = 4_000_000;
const BROAD: &str = r"(?i)\b(explore|investigate|search (the )?(whole|entire)|entire (code ?base|repo)|whole (code ?base|repo)|find all|look through|survey)\b";
const PATHISH: &str = r"[\w.-]+/[\w./-]+|\b\w+\.(rs|md|py|nix|toml|sh|json)\b";
const LOG_LIMIT: &str =
    r"\s-\d+|\s-n\s*\d+|--max-count|--oneline\s+-|\|\s*(head|tail|wc)\b|--since|--stat\s+-1";

pub fn not_text(path: &str) -> bool {
    re(r"(?i)\.(png|jpe?g|gif|webp|bmp|ico|pdf|ipynb|svg)$").is_match(path)
}

/// Lines of a text file, or 0 when small, unreadable or too large to scan cheaply.
pub fn line_count(path: &Path) -> usize {
    let size = std::fs::metadata(path).map_or(0, |m| m.len());

    if !(BIG_BYTES..=MAX_SCAN).contains(&size) {
        return 0;
    }

    std::fs::read(path).map_or(0, |bytes| bytes.iter().filter(|b| **b == b'\n').count() + 1)
}

pub fn stamp(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;

    Some(format!(
        "{}:{}",
        meta.mtime() * 1_000_000_000 + meta.mtime_nsec(),
        meta.len()
    ))
}

pub fn find_hint(path: &str) -> String {
    if path.ends_with(".rs") {
        format!("`just ctx outline {path}` then `just ctx show NAME` (or `just ctx find TERMS`), ")
    } else if path.ends_with(".md") {
        format!("`just section {path} \"Heading\"` (or the Grep tool), ")
    } else {
        "the Grep tool for a pattern, ".to_string()
    }
}

pub fn abspath(data: &Json, raw: &str) -> PathBuf {
    repo::normalize(&cwd_of(data).join(raw))
}

/// Required agent instructions are always readable.
pub fn is_instruction(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());

    matches!(name.as_deref(), Some("AGENTS.md" | "CLAUDE.md"))
        || (text.contains("/docs/agents/") && text.ends_with(".md"))
}

fn base_name(path: &Path) -> String {
    path.file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned())
}

/// Read key of a whole-file read (no offset, no limit).
pub fn whole_key(path: &Path) -> String {
    read_key(path, &Json::Null)
}

fn read_key(path: &Path, input: &Json) -> String {
    let parts = vec![
        Json::Str(path.to_string_lossy().into_owned()),
        input.get("offset").clone(),
        input.get("limit").clone(),
    ];

    Json::Arr(parts).write()
}

pub fn check_read(data: &Json, state: &mut State) -> Option<String> {
    let input = data.get("tool_input");
    let raw = input.get("file_path").as_str().unwrap_or("");

    if raw.is_empty() || not_text(raw) {
        return None;
    }

    let path = abspath(data, raw);

    if !path.is_file() || is_instruction(&path) {
        return None;
    }

    let key = read_key(&path, input);
    let name = base_name(&path);

    let seen = state.reads.get(&key)?.clone();

    if Some(&seen.0) == stamp(&path).as_ref() && state.refuse_once(&format!("re:{key}"), false) {
        return Some(format!(
            "REREAD: {name} (same range) was read at {} and is unchanged; its content is already \
in your context. Need another part: Read with offset/limit. Need it again: repeat the same Read once.",
            seen.1
        ));
    }

    None
}

pub fn record_read(data: &Json, state: &mut State) {
    let input = data.get("tool_input");
    let raw = input.get("file_path").as_str().unwrap_or("");

    if raw.is_empty() {
        return;
    }

    let path = abspath(data, raw);

    if data.get("tool_name").as_str() != Some("Read") {
        let name = path.to_string_lossy().into_owned();
        state.reads.retain(|key, _| {
            Json::parse(key)
                .ok()
                .is_none_or(|k| k.items().first().and_then(Json::as_str) != Some(&name))
        });

        return;
    }

    if path.is_file()
        && !is_instruction(&path)
        && let Some(stamp) = stamp(&path)
    {
        state.reads.insert(read_key(&path, input), (stamp, now()));
    }
}

/// `HH:MM:SS` (UTC) of the current time.
pub fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());

    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600 % 24,
        secs / 60 % 60,
        secs % 60
    )
}

pub fn check_agent(data: &Json, state: &mut State) -> Option<String> {
    let prompt = data.get("tool_input").get("prompt").as_str().unwrap_or("");
    let head: String = prompt.chars().take(80).collect();

    if re(BROAD).is_match(prompt)
        && !re(PATHISH).is_match(prompt)
        && state.refuse_once(&format!("agent:{head}"), true)
    {
        return Some(
            "BROAD AGENT PROMPT: name the files, crates or symbols to look at and the expected answer size; \
a subagent exploring blind rereads the tree. Cheap leads: `just layout WORD`, `just ctx find TERMS`. \
Prompt is intentional: repeat the same call once."
                .to_string(),
        );
    }

    None
}

pub fn check_bash(data: &Json, state: &mut State) -> Option<String> {
    let cmd = data.get("tool_input").get("command").as_str().unwrap_or("");

    if re(r"^\s*git\s+log\b").is_match(cmd)
        && !re(LOG_LIMIT).is_match(cmd)
        && state.refuse_once("gitlog", true)
    {
        return Some("UNBOUNDED git log: add `-n 20 --oneline` or a path. Need all: repeat the same command once.".to_string());
    }

    None
}

/// The hook's full response for one stdin document; `root` holds the per-agent state files.
pub fn respond(input: &str, root: &Path) -> Outcome {
    let Ok(data) = Json::parse(input) else {
        return Outcome::allow();
    };

    let Some(path) = state_path(&data, root) else {
        return Outcome::allow();
    };

    let mut state = State::load(&path);

    match field(&data, "hook_event_name").and_then(Json::as_str) {
        Some("SessionStart") => state = State::default(),
        Some("PostToolUse") => record_read(&data, &mut state),
        _ => {
            let fix = match data.get("tool_name").as_str() {
                Some("Read") => fix_read(&data),
                Some("Grep") => fix_grep(&data),
                Some("Bash") => fix_repeat_cat(&data, &mut state),
                _ => None,
            };

            if let Some(fix) = fix {
                state.save(&path);

                return fix;
            }

            let reason = match data.get("tool_name").as_str() {
                Some("Read") => check_read(&data, &mut state),
                Some("Agent" | "Task") => check_agent(&data, &mut state),
                Some("Bash") => check_bash(&data, &mut state),
                _ => None,
            };
            state.save(&path);

            return reason.map_or_else(Outcome::allow, |r| Outcome::block(&r));
        }
    }

    state.save(&path);

    Outcome::allow()
}

pub fn run(_args: &[String]) -> ExitCode {
    serve(|input| respond(input, &std::env::temp_dir()))
}
