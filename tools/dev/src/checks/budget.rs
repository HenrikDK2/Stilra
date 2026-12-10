//! Cap the instructions every agent session must read, so they cannot silently grow.

use crate::common::{Result, finish, repo};
use std::process::ExitCode;

const BUDGETS: &[(&str, usize, &[&str])] = &[
    ("worker", 4300, &["AGENTS.md", "docs/workflow/worker.md"]),
    ("lead", 7500, &["AGENTS.md", "docs/workflow/lead.md"]),
];
const HANDOFF: &str = ".agents/lead-handoff.md";
const HANDOFF_LINES: usize = 80;
const HANDOFF_BYTES: usize = 12000;
const HANDOFF_LINE_BYTES: usize = 600;

fn problems() -> Result<Vec<String>> {
    let root = repo::root();
    let mut found = Vec::new();

    for (role, limit, files) in BUDGETS {
        let mut size = 0;

        for name in *files {
            let meta = std::fs::metadata(root.join(name)).map_err(|e| format!("{name}: {e}"))?;
            size += usize::try_from(meta.len()).unwrap_or(usize::MAX);
        }

        if size > *limit {
            found.push(format!(
                "{role} mandatory chain {size} B > {limit} B ({})",
                files.join(", ")
            ));
        }
    }

    let Ok(text) = std::fs::read_to_string(root.join(HANDOFF)) else {
        return Ok(found);
    };

    let lines: Vec<&str> = text.lines().collect();
    let longest = lines.iter().map(|line| line.len()).max().unwrap_or(0);

    if lines.len() > HANDOFF_LINES {
        found.push(format!(
            "{HANDOFF}: {} lines > {HANDOFF_LINES}",
            lines.len()
        ));
    }

    if text.len() > HANDOFF_BYTES {
        found.push(format!(
            "{HANDOFF}: {} B > {HANDOFF_BYTES} B (history belongs in git log)",
            text.len()
        ));
    }

    if longest > HANDOFF_LINE_BYTES {
        found.push(format!(
            "{HANDOFF}: line of {longest} B > {HANDOFF_LINE_BYTES} B; split or cut"
        ));
    }

    Ok(found)
}

pub fn check() -> Result<()> {
    let found = problems()?;

    if found.is_empty() {
        return Ok(());
    }

    Err(found
        .iter()
        .map(|p| format!("context-budget: {p}"))
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
