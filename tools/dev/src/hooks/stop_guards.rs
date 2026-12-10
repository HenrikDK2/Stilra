//! Stop hooks: keep the lead handoff current, keep a briefed worker working until it hands off.
//!
//! Lead: ending the turn is refused while the handoff has uncommitted edits, commits landed after
//! the last handoff update, or the branch is unpushed; a live PID in `.target/lead/gating` or a
//! running merge script lets the turn end. Worker: while `.target/worker/brief` exists, stopping
//! is refused until `.target/worker/handoff` says `done <sha>` (pushed, clean, gates recorded),
//! `waiting: <question>` or `blocked: <reason>`; a live PID in `.target/worker/waiting` is a
//! background job the worker must wait for in the foreground.

use super::io::{Out, git, lead_branch, root, stop_block};
use crate::common::json::Json;
use std::path::Path;

const HANDOFF: &str = ".agents/lead-handoff.md";

fn pid_alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn first_pid(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path)
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// True while the PID in `.target/lead/gating` lives: gates run, push only after they pass.
fn gating(root: &Path) -> bool {
    first_pid(&root.join(".target/lead/gating")).is_some_and(pid_alive)
}

/// True while a merge script (`lead_merge.py`, `scripts/dev/merge`, `stilra-dev merge`) runs.
fn merging() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };

    entries.flatten().any(|entry| {
        let Ok(bytes) = std::fs::read(entry.path().join("cmdline")) else {
            return false;
        };

        let words: Vec<&[u8]> = bytes.split(|b| *b == 0).take(4).collect();
        let ends = |w: &&[u8]| w.ends_with(b"lead_merge.py") || w.ends_with(b"dev/merge");
        let tool = words.first().is_some_and(|w| w.ends_with(b"stilra-dev"))
            && words.get(1) == Some(&&b"merge"[..]);

        words.iter().any(ends) || tool
    })
}

fn lead_refusal() -> Option<String> {
    let root = root();
    let handoff = root.join(HANDOFF);

    if !handoff.is_file() || root.join(".target/worker/brief").is_file() {
        return None;
    }

    let text = std::fs::read_to_string(&handoff).ok()?;

    if Some(git(&["branch", "--show-current"])) != lead_branch(&text) || gating(&root) || merging()
    {
        return None;
    }

    let spec = format!(":/{HANDOFF}");

    if !git(&["status", "--porcelain", "--", &spec]).is_empty() {
        return Some(format!("Commit and push the edited {HANDOFF}."));
    }

    let last = git(&["log", "-1", "--format=%H", "--", &spec]);

    let mut later = if last.is_empty() {
        "1".to_string()
    } else {
        git(&["rev-list", "--count", &format!("{last}..HEAD")])
    };

    // Commits that only touch .agents/ (plans, handoff itself) carry no state to record.
    let outside = if last.is_empty() {
        "x".to_string()
    } else {
        git(&[
            "diff",
            "--name-only",
            &last,
            "HEAD",
            "--",
            ":/",
            ":(top,exclude).agents",
        ])
    };

    if later != "0" && outside.is_empty() {
        later = "0".into();
    }

    if later != "0" {
        return Some(format!(
            "{later} commit(s) landed after the last {HANDOFF} update. Update Base, Workers, \
             Queued, Known failures and Next actions, then commit and push it."
        ));
    }

    // Only commits missing upstream can be pushed; behind or no upstream is not the lead's to fix.
    let unpushed = git(&["rev-list", "--count", "@{upstream}..HEAD"]);

    (!unpushed.is_empty() && unpushed != "0").then(|| {
        format!("Unpushed commits: `git push origin HEAD` so {HANDOFF} survives this session.")
    })
}

pub fn lead(_event: &Json) -> Out {
    lead_refusal().map_or(Out::Pass, |reason| stop_block(&reason))
}

/// True when lint passed on HEAD's clean tree, or the brief waives gates.
fn gate_passed(root: &Path, checklist: &str) -> bool {
    if checklist
        .lines()
        .any(|line| line.trim_start().starts_with("- [~] gates:"))
    {
        return true;
    }

    let tree = git(&["rev-parse", "HEAD^{tree}"]);
    let Ok(entries) = std::fs::read_dir(root.join(".target/gate-cache")) else {
        return false;
    };

    entries.flatten().any(|entry| {
        let named = entry
            .file_name()
            .to_string_lossy()
            .starts_with("lint-pass-");
        let content = std::fs::read_to_string(entry.path())
            .ok()
            .and_then(|t| Json::parse(&t).ok());

        named && content.is_some_and(|json| json.get("tree").as_str() == Some(tree.as_str()))
    })
}

fn open_items(checklist: &str) -> Vec<&str> {
    checklist
        .lines()
        .filter(|line| line.contains("- [ ]"))
        .collect()
}

fn worker_refusal() -> Option<String> {
    let root = root();
    let brief = root.join(".target/worker/brief");

    if !brief.is_file() {
        return None;
    }

    // Ending the turn on a running job stalled workers until a lead nudge.
    if let Some(pid) =
        first_pid(&root.join(".target/worker/waiting")).filter(|p| *p > 1 && pid_alive(*p))
    {
        return Some(format!(
            "Background job {pid} still runs; an ended turn may never wake. Wait in the \
             foreground: `timeout 590 tail --pid={pid} -f /dev/null` (Bash timeout 600000), \
             then read its log."
        ));
    }

    let checklist = std::fs::read_to_string(&brief).ok()?.trim().to_string();
    let Ok(state) = std::fs::read_to_string(root.join(".target/worker/handoff")) else {
        let open = open_items(&checklist).join("\n");

        return Some(format!(
            "Brief open:\n{}\nStop needs .target/worker/handoff: `done <pushed sha>`, `blocked: \
             <decision needed>` or `waiting: <question sent to lead>`; background job: its PID in \
             .target/worker/waiting.",
            if open.is_empty() {
                "(all marked)"
            } else {
                &open
            }
        ));
    };

    let state = state.trim();

    for prefix in ["blocked:", "waiting:"] {
        if state.starts_with(prefix) && state.chars().count() > prefix.len() + 10 {
            return None;
        }
    }

    if state.starts_with("done ") {
        return done_refusal(&root, &checklist, state);
    }

    Some(
        "`.target/worker/handoff` must start with `done <sha>`, `blocked: <reason>` or \
         `waiting: <question sent>`."
            .into(),
    )
}

fn done_refusal(root: &Path, checklist: &str, state: &str) -> Option<String> {
    let open = open_items(checklist);

    if !open.is_empty() {
        return Some(format!(
            "Unfinished brief items; do them, or mark `- [~] <why it cannot run here>` and hand \
             off as `blocked:` if the lead must decide:\n{}",
            open.join("\n")
        ));
    }

    let named = state.split_whitespace().nth(1).unwrap_or("");
    let sha = git(&["rev-parse", "--verify", &format!("{named}^{{commit}}")]);
    let upstream = git(&["rev-parse", "--verify", "@{upstream}"]);

    if sha.is_empty() {
        return Some(format!(
            "`{state}` names no commit; record the pushed handoff SHA."
        ));
    }

    let head = git(&["rev-parse", "HEAD"]);
    let short = |s: &str| s.chars().take(9).collect::<String>();

    if sha != head {
        return Some(format!(
            "Handoff names {}, HEAD is {}: write `done {}` to it.",
            short(&sha),
            short(&head),
            short(&head)
        ));
    }

    if sha != upstream {
        return Some("HEAD is not pushed: `git push -u origin HEAD`.".into());
    }

    if !git(&["status", "--porcelain", "--untracked-files=no"]).is_empty() {
        return Some(
            "Tracked changes are uncommitted; commit or revert them before handing off.".into(),
        );
    }

    (!gate_passed(root, checklist)).then(|| {
        "No lint pass recorded for HEAD's clean tree. Run the brief's gates at HEAD \
         (`scripts/dev/dev just gate --changed` or `just lint` both record it), or \
         mark `- [~] gates: <why they cannot run here>` in the brief."
            .into()
    })
}

pub fn worker(_event: &Json) -> Out {
    worker_refusal().map_or(Out::Pass, |reason| stop_block(&reason))
}
