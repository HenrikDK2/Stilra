//! Role delivery and task-local context. The stamp is not a permission grant.

use crate::{Result, repo::HANDOFF, sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Start,
    Prompt,
    Guard,
}

impl Phase {
    pub fn event(self) -> &'static str {
        match self {
            Self::Start => "SessionStart",
            Self::Prompt => "UserPromptSubmit",
            Self::Guard => "PreToolUse",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Solo,
    Worker,
    Lead,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Solo => "solo",
            Self::Worker => "worker",
            Self::Lead => "lead",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        match name {
            "solo" => Some(Self::Solo),
            "worker" => Some(Self::Worker),
            "lead" => Some(Self::Lead),
            _ => None,
        }
    }
}

fn assignment(prompt: &str) -> Option<Role> {
    let prompt = prompt.to_lowercase().replace('’', "'");
    let mut role = None;

    for part in prompt.split(['\n', '.', ',', ';', '!', '?']) {
        for (prefix, candidate) in [
            ("you are the lead", Role::Lead),
            ("you're the lead", Role::Lead),
            ("you are lead", Role::Lead),
            ("act as the lead", Role::Lead),
            ("act as lead", Role::Lead),
            ("role: lead", Role::Lead),
            ("you are a worker", Role::Worker),
            ("you are the worker", Role::Worker),
            ("you're the worker", Role::Worker),
            ("role: worker", Role::Worker),
            ("you are the only agent", Role::Solo),
            ("single agent", Role::Solo),
            ("role: solo", Role::Solo),
        ] {
            if let Some(tail) = part.trim().strip_prefix(prefix)
                && tail.chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_')
            {
                role = Some(candidate);
            }
        }
    }

    role
}

fn delegated(root: &Path, branch: &str) -> bool {
    root.join(".target/worker/brief").is_file()
        || branch.starts_with("worker/")
        || branch.starts_with("wip/")
}

fn default_role(branch: &str, handoff: &str) -> Role {
    let header = handoff.lines().next().unwrap_or("");
    let named = format!("`{branch}`");
    let matches = !branch.is_empty()
        && (header.contains(&named) || section(handoff, "Base").contains(&named));

    if !header.contains("single agent") && (branch == "main" || matches) {
        Role::Lead
    } else {
        Role::Solo
    }
}

fn section<'a>(text: &'a str, heading: &str) -> &'a str {
    let title = format!("## {heading}\n");
    let Some((_, rest)) = text.split_once(&title) else {
        return "";
    };

    rest.split("\n## ").next().unwrap_or("").trim()
}

fn instructions(root: &Path, role: Role) -> Result<String> {
    let file = match role {
        Role::Lead => "docs/workflow/lead.md",
        _ => "docs/workflow/worker.md",
    };
    let text = fs::read_to_string(root.join(file)).map_err(|e| format!("{file}: {e}"))?;

    if role == Role::Lead {
        return Ok(format!("You are the lead. Required role instructions ({file}):\n{text}"));
    }

    let sections = match role {
        Role::Solo => ["Rules", "Plan before editing", "Single-agent handoff", "Handoff"],
        _ => ["Rules", "Plan before editing", "Cloud worker", "Handoff"],
    };
    let mut out = format!(
        "You are the {} agent. Required role instructions ({file}):\n",
        role.name()
    );

    for heading in sections {
        let body = section(&text, heading);

        if body.is_empty() {
            return Err(format!("{file}: missing required section {heading}"));
        }

        out.push_str(&format!("\n## {heading}\n{body}\n"));
    }

    Ok(out)
}

fn handoff_requested(prompt: &str) -> bool {
    let prompt = prompt.to_lowercase();

    prompt.split(['\n', '.', '!', ';']).any(|part| {
        let part = part.trim().trim_start_matches("please ");
        let first = part.split_whitespace().next().unwrap_or("");

        !part.ends_with('?')
            && part.contains("handoff")
            && [
                "fix", "implement", "work", "complete", "finish", "continue", "do", "execute", "resume",
            ]
            .contains(&first)
    })
}

fn handoff_context(text: &str, role: Role) -> String {
    let mut out = format!(
        "\nActive work ({HANDOFF}):\n{}\n",
        text.lines().next().unwrap_or("")
    );
    let headings: &[&str] = if role == Role::Lead {
        &[
            "Base", "Start here", "Gate", "Owner requests (open)", "Decisions", "Next actions",
        ]
    } else {
        &["Start here", "Gate", "Context"]
    };

    for heading in headings {
        let body = section(text, heading);

        if body.is_empty() {
            continue;
        }

        if out.len() + body.len() < 3500 {
            out.push_str(&format!("\n## {heading}\n{body}\n"));
        } else {
            out.push_str(&format!("Read full {HANDOFF} section: {heading}.\n"));
        }
    }

    let mut tasks = section(text, "Tasks").lines();

    if let Some(task) = tasks.find(|line| line.starts_with("- [ ]")) {
        out.push_str(&format!("\nNext unchecked task (respect dependencies):\n{task}\n"));

        for line in tasks.take_while(|line| !line.starts_with("- ")) {
            out.push_str(line);
            out.push('\n');
        }
    }

    if role == Role::Lead {
        out.push_str("Reconcile Workers and the uncommitted journal when resuming lead work.\n");
    }

    out.push_str("Implement authorized work; read other handoff sections only if needed. ");
    out.push_str("After each gated commit, tick the task and retrieve the next open item.\n");
    out.push_str("When Tasks is complete, inspect Then before integrating.\n");

    out
}

#[derive(Default)]
struct Stamp {
    role: Option<Role>,
    active: bool,
    rules: String,
    work: String,
}

fn stamp_path(root: &Path, session: &str) -> Option<PathBuf> {
    (!session.is_empty()).then(|| {
        root.join(".target/agent-context")
            .join(sha256::hex(session.as_bytes()))
    })
}

/// No prompt, transcript or source text is stored.
fn read_stamp(path: Option<&Path>) -> Stamp {
    let Some(raw) = path.and_then(|path| fs::read_to_string(path).ok()) else {
        return Stamp::default();
    };
    let mut fields = raw.split_whitespace();

    Stamp {
        role: fields.next().and_then(Role::parse),
        active: fields.next() == Some("handoff"),
        rules: fields.next().unwrap_or("").to_string(),
        work: fields.next().unwrap_or("").to_string(),
    }
}

fn save(path: &Path, role: Role, active: bool, rules: &str, work: &str) -> Result<()> {
    let parent = path.parent().ok_or("missing context directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mode = if active { "handoff" } else { "task" };
    fs::write(&temp, format!("{} {mode} {rules} {work}\n", role.name()))
        .map_err(|e| e.to_string())?;
    fs::rename(&temp, path).map_err(|e| e.to_string())
}

/// Reload only changed context; Start restores it after compaction, resume or clear.
/// Fresh unassigned sessions defer selection until the first prompt or guarded call.
pub fn load(
    root: &Path,
    session: &str,
    branch: &str,
    phase: Phase,
    request: &str,
) -> Result<Option<String>> {
    let path = stamp_path(root, session);
    let stamp = read_stamp(path.as_deref());
    let worker = delegated(root, branch);

    if phase == Phase::Start
        && matches!(request, "startup" | "fork")
        && stamp.role.is_none()
        && !worker
    {
        return Ok(None);
    }

    let handoff = fs::read_to_string(root.join(HANDOFF)).unwrap_or_default();
    let explicit = (phase == Phase::Prompt).then(|| assignment(request)).flatten();
    let requested = phase == Phase::Prompt && handoff_requested(request);
    let role = if worker {
        Role::Worker
    } else {
        explicit.or(stamp.role).unwrap_or_else(|| {
            if requested {
                Role::Solo
            } else {
                default_role(branch, &handoff)
            }
        })
    };
    let active = role != Role::Worker
        && !handoff.is_empty()
        && (requested || stamp.active || role == Role::Lead
            || (phase == Phase::Start && stamp.role.is_none()));
    let rules = instructions(root, role)?;
    let work = if active {
        handoff_context(&handoff, role)
    } else {
        String::new()
    };
    let rule_hash = sha256::hex(format!("{branch}\n{rules}").as_bytes());
    let work_hash = sha256::hex(work.as_bytes());
    let mut body = String::new();

    if phase == Phase::Start || rule_hash != stamp.rules {
        body.push_str(&rules);
    }

    if active && (phase == Phase::Start || work_hash != stamp.work) {
        body.push_str(&work);
    }

    if requested && handoff.is_empty() && role != Role::Worker {
        return Err(format!("requested handoff is missing: {HANDOFF}"));
    }

    if worker && explicit.is_some_and(|role| role != Role::Worker) {
        body.push_str(
            "\nDelegated checkout remains worker; resolve role/ownership conflict with owner.\n",
        );
    }

    if body.is_empty() {
        return Ok(None);
    }

    if let Some(path) = path {
        save(&path, role, active, &rule_hash, &work_hash)?;
    } else if phase == Phase::Guard {
        return Err("missing session_id; cannot establish role delivery".into());
    }

    Ok(Some(body))
}

/// The selected role is advisory for workflow reminders, never authorization.
pub fn selected(root: &Path, session: &str, branch: &str) -> &'static str {
    if delegated(root, branch) {
        return "worker";
    }

    let stamp = read_stamp(stamp_path(root, session).as_deref());
    let handoff = fs::read_to_string(root.join(HANDOFF)).unwrap_or_default();

    stamp.role.unwrap_or_else(|| default_role(branch, &handoff)).name()
}

#[cfg(test)]
#[path = "agent_context_tests.rs"]
mod tests;
