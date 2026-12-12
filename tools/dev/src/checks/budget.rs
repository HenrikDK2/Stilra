//! Cap the instructions every agent session must read, so they cannot silently grow.

use crate::common::{Result, finish, repo};
use std::process::ExitCode;

const BUDGETS: &[(&str, usize, &[&str])] = &[
    ("root", 1300, &["AGENTS.md"]),
    ("worker", 3900, &["AGENTS.md", "docs/workflow/worker.md"]),
    ("lead", 5600, &["AGENTS.md", "docs/workflow/lead.md"]),
];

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
