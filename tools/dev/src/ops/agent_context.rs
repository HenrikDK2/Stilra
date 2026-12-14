//! Load one agent role and authoritative documents for an explicit task scope.

use super::{agent_documents, agent_options, agent_packet, agent_routes};
use crate::common::{Result, finish, git, repo};
use std::process::ExitCode;

fn validate_components() -> Result<()> {
    for path in git::working_files(&[])? {
        let Some(component) = path.strip_suffix("/Cargo.toml") else {
            continue;
        };
        let depth = component.split('/').count();
        let member = (depth == 3
            && (component.starts_with("packages/") || component.starts_with("libs/")))
            || (depth == 2 && component.starts_with("tools/"));

        if member && repo::root().join(&path).is_file() && !agent_routes::classifies(component) {
            return Err(format!(
                "agent context: unclassified workspace component {component}"
            ));
        }
    }

    Ok(())
}

/// Verify all routes, even those outside the current task, and native bootstrap imports.
pub fn validate() -> Result<()> {
    let mut documents = agent_documents::known("lead");
    agent_documents::append(&mut documents, &[agent_documents::WORKER]);

    for path in documents {
        agent_documents::read(path)?;
    }

    validate_components()?;

    let entry = agent_documents::read("AGENTS.md")?;

    if !entry.contains("(docs/agents/SHARED.md)") {
        return Err("AGENTS.md must link to (docs/agents/SHARED.md)".into());
    }

    let claude = agent_documents::read("CLAUDE.md")?;

    if !claude.lines().any(|line| line.trim() == "@AGENTS.md") {
        return Err("CLAUDE.md must import the root contract with a line: @AGENTS.md".into());
    }

    let copilot = agent_documents::read(".github/copilot-instructions.md")?;

    if !copilot.contains("(../AGENTS.md)") {
        return Err(".github/copilot-instructions.md must link to (../AGENTS.md)".into());
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(
        agent_options::selection(args)
            .and_then(|selected| agent_packet::prepare(&selected))
            .and_then(agent_packet::Packet::deliver),
    )
}

pub fn run_check(args: &[String]) -> ExitCode {
    finish(if args.is_empty() {
        validate()
    } else {
        Err("usage: check-agent-context".into())
    })
}
