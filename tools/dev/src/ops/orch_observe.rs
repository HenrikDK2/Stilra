//! Observe worker branches without inference: tip, age, status trailers, conflict, merge queue.
//!
//! The tip commit of a worker branch carries trailers (last paragraph of the body):
//! `Worker-Status: working | done | blocked | waiting`, `Worker-Gates: lint=0 verdict=0`
//! (gate=exit code or pass/fail; no `=`: prose) and `Worker-Ask: <one-line question>`.
//! Branches without trailers fall back to body markers (`blocked:` line; `done` or `gates` line).

use super::lead_git::{quiet, raw};
use crate::common::json::Json;
use regex_lite::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const PASS: [&str; 6] = ["0", "pass", "ok", "passed", "green", "clean"];
const STATES: [&str; 4] = ["working", "done", "blocked", "waiting"];

#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub sha: String,
    pub time: i64,
    pub ahead: i64,
    pub status: Option<String>,
    pub gates: Vec<(String, String)>,
    pub failed: Vec<String>,
    pub ask: String,
    pub conflict: bool,
}

/// `stress=20/20`: a count that all passed.
fn full_count(value: &str) -> bool {
    value
        .split_once('/')
        .is_some_and(|(a, b)| a == b && !a.is_empty() && a.chars().all(|c| c.is_ascii_digit()))
}

/// Status, gates and ask declared by a commit body; status `None` when nothing is declared.
pub fn parse_status(body: &str) -> Seen {
    let trailer =
        Regex::new(r"(?im)^Worker-(Status|Gates|Ask):[ \t]*(.*?)[ \t]*$").expect("trailer pattern");
    let mut found: BTreeMap<String, String> = BTreeMap::new();

    for hit in trailer.captures_iter(body) {
        found.insert(hit[1].to_lowercase(), hit[2].to_string());
    }

    let mut gates: Vec<(String, String)> = Vec::new();

    for item in found
        .get("gates")
        .map_or("", String::as_str)
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
    {
        // Prose ("lint ok; journey files 3/3") declares no gate: never report it as a failure.
        if let Some((name, value)) = item.split_once('=').filter(|(name, _)| !name.is_empty()) {
            let value = if value.is_empty() { "?" } else { value };

            match gates.iter_mut().find(|(known, _)| known == name) {
                Some(slot) => slot.1 = value.to_string(),
                None => gates.push((name.to_string(), value.to_string())),
            }
        }
    }

    let mut status = found
        .get("status")
        .map(|s| s.to_lowercase())
        .filter(|s| !s.is_empty());
    let mut ask = found.get("ask").cloned().unwrap_or_default();

    if !status.as_deref().is_some_and(|s| STATES.contains(&s)) {
        let blocked = Regex::new(r"(?im)^blocked:[ \t]*(.*)$").expect("blocked pattern");
        let done = Regex::new(r"(?im)^(?:done\b|gates?\b)").expect("done pattern");

        if let Some(hit) = blocked.captures(body) {
            status = Some("blocked".to_string());

            if ask.is_empty() {
                ask = hit[1].to_string();
            }
        } else {
            status = done.is_match(body).then(|| "done".to_string());
        }
    }

    let mut failed: Vec<String> = gates
        .iter()
        .filter(|(_, v)| !PASS.contains(&v.to_lowercase().as_str()) && !full_count(v))
        .map(|(k, _)| k.clone())
        .collect();
    failed.sort();

    Seen {
        status,
        gates,
        failed,
        ask,
        ..Seen::default()
    }
}

/// One fetch of main and the named branches that exist on origin (missing ones skipped).
pub fn fetch(root: &Path, branches: &[String]) -> Vec<String> {
    let listing = quiet(root, &["ls-remote", "--heads", "origin"]);
    let present: Vec<&str> = listing
        .split_whitespace()
        .filter_map(|n| n.strip_prefix("refs/heads/"))
        .collect();
    let mut wanted: Vec<String> = branches
        .iter()
        .filter(|b| present.contains(&b.as_str()))
        .cloned()
        .collect();
    wanted.sort();
    wanted.dedup();
    let mut args = vec!["fetch", "--quiet", "--prune", "origin", "main"];
    args.extend(wanted.iter().map(String::as_str));
    quiet(root, &args);

    wanted
}

pub fn resolve_base(base: Option<&str>) -> String {
    let b = base.unwrap_or("").trim();
    if b.is_empty() || b == "main" {
        "origin/main".to_string()
    } else if b.starts_with("origin/") || b.starts_with("refs/") {
        b.to_string()
    } else {
        format!("origin/{b}")
    }
}

pub fn conflicts_base(root: &Path, base: &str, reference: &str) -> bool {
    let base_ref = resolve_base(Some(base));
    raw(root, &["merge-tree", "--write-tree", &base_ref, reference])
        .status
        .code()
        == Some(1)
}

/// Observation of `origin/branch`, or `None` when the branch does not exist.
pub fn observe_base(root: &Path, branch: &str, base: Option<&str>) -> Option<Seen> {
    let reference = format!("origin/{branch}");
    let record = quiet(root, &["log", "-1", "--format=%H%x00%ct%x00%B", &reference]);

    if record.is_empty() {
        return None;
    }

    let base_ref = resolve_base(base);
    let mut parts = record.splitn(3, '\0');
    let sha = parts.next().unwrap_or("").to_string();
    let stamp: i64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
    let body = parts.next().unwrap_or("");
    let ahead: i64 = quiet(
        root,
        &["rev-list", "--count", &format!("{base_ref}..{reference}")],
    )
    .parse()
    .unwrap_or(0);
    let mut seen = Seen {
        sha,
        time: stamp,
        ahead,
        ..parse_status(body)
    };

    seen.conflict =
        seen.status.as_deref() == Some("done") && conflicts_base(root, &base_ref, &reference);

    Some(seen)
}

pub fn load_tasks(root: &Path) -> Json {
    let path = root.join(".target/lead/state/tasks.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|text| Json::parse(&text).ok())
        .unwrap_or(Json::Obj(Vec::new()))
}

pub fn task_base_for_branch(name: &str, tasks: &Json) -> Option<String> {
    for (_, t) in tasks.fields() {
        let b = t.get("branch").as_str().unwrap_or("");
        let short_b = b.strip_prefix("origin/").unwrap_or(b);
        let short_name = name.strip_prefix("origin/").unwrap_or(name);
        if b == name || short_b == short_name || b == format!("worker/{short_name}") {
            if let Some(base) = t
                .get("base")
                .as_str()
                .or_else(|| t.get("base_branch").as_str())
            {
                if !base.is_empty() {
                    return Some(base.to_string());
                }
            }
        }
    }
    None
}

/// Merge queue entries by branch; the newest entry per branch wins.
pub fn queue_entries(root: &Path) -> BTreeMap<String, Json> {
    let text = fs::read_to_string(root.join(".target/lead/queue.json")).unwrap_or_default();
    let entries = Json::parse(&text).unwrap_or(Json::Null);

    entries
        .items()
        .iter()
        .map(|e| {
            (
                e.get("branch").as_str().unwrap_or("").to_string(),
                e.clone(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::parse_status;

    #[test]
    fn trailers_gates_and_legacy_markers() {
        let seen = parse_status(
            "x\n\nWorker-Status: Done\nWorker-Gates: lint=0 stress=20/20 verdict=1 prose; ok",
        );

        assert_eq!(seen.status.as_deref(), Some("done"));
        assert_eq!(seen.failed, ["verdict"]);
        assert_eq!(
            parse_status("blocked: need an answer").ask,
            "need an answer"
        );
        assert_eq!(
            parse_status("gates: lint ok").status.as_deref(),
            Some("done")
        );
        assert_eq!(parse_status("just work").status, None);
    }
}
