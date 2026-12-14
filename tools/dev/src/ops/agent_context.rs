//! Load one agent role and the authoritative documents for an explicit task scope.

use super::agent_routes;
use crate::common::{Result, finish, repo};
use std::path::{Component, Path};
use std::process::ExitCode;

const USAGE: &str = "usage: agent-context lead|worker [--list] [--area NAME ...] [PATH ...]; supply an area or path";
const COMMON: &[&str] = &[
    "AGENTS.md",
    "docs/development/coding-style.md",
    "docs/architecture/component-boundaries.md",
    "docs/development/checks.md",
];
const LEAD: &str = "docs/development/agents/LEAD.md";
const WORKER: &str = "docs/development/agents/WORKER.md";

struct Selection<'a> {
    role: &'a str,
    list: bool,
    documents: Vec<&'static str>,
}

fn append(documents: &mut Vec<&'static str>, paths: &[&'static str]) {
    for path in paths {
        if !documents.contains(path) {
            documents.push(path);
        }
    }
}

fn selector_path(value: &str) -> Result<String> {
    let path = Path::new(value);
    let unsafe_part = path.components().any(|part| {
        matches!(
            part,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });

    if value.contains(['\\', ':']) || value.chars().any(char::is_control) || unsafe_part {
        return Err(format!(
            "unsafe task path {value:?}: use a repository-relative path"
        ));
    }

    let parts: Vec<&str> = value
        .split('/')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();

    if parts.is_empty() {
        return Err("empty task path: use --area general for repository-wide work".into());
    }

    Ok(parts.join("/"))
}

fn selection(args: &[String]) -> Result<Selection<'_>> {
    let Some((role, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    let role_doc = match role.as_str() {
        "lead" => LEAD,
        "worker" => WORKER,
        _ => return Err(format!("unknown agent role {role:?}; {USAGE}")),
    };
    let mut selected = Selection {
        role,
        list: false,
        documents: vec![COMMON[0], role_doc],
    };
    append(&mut selected.documents, &COMMON[1..]);
    append(&mut selected.documents, agent_routes::GENERAL);
    let mut scoped = false;
    let mut arguments = rest.iter();

    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--list" => selected.list = true,
            "--area" => {
                let area = arguments.next().ok_or("--area requires a name")?;
                let documents = agent_routes::area(area).ok_or_else(|| {
                    format!(
                        "unknown agent area {area:?}; choose {}",
                        agent_routes::names()
                    )
                })?;
                append(&mut selected.documents, documents);
                scoped = true;
            }
            option if option.starts_with('-') => {
                return Err(format!("unknown agent-context option {option:?}; {USAGE}"));
            }
            value => {
                let path = selector_path(value)?;
                append(&mut selected.documents, &agent_routes::for_path(&path));
                scoped = true;
            }
        }
    }

    if !scoped {
        return Err(USAGE.into());
    }

    Ok(selected)
}

fn read_document(path: &str) -> Result<String> {
    let full = repo::root().join(path);
    let resolved = full
        .canonicalize()
        .map_err(|error| format!("agent context: required document {path}: {error}"))?;

    if !resolved.starts_with(repo::root()) {
        return Err(format!(
            "agent context: required document {path} leaves the repository"
        ));
    }

    let body = std::fs::read_to_string(&resolved)
        .map_err(|error| format!("agent context: required document {path}: {error}"))?;

    if body.trim().is_empty() {
        return Err(format!("agent context: required document {path} is empty"));
    }

    Ok(body)
}

fn render(args: &[String]) -> Result<String> {
    let selected = selection(args)?;
    let mut output = format!("# Agent context: {}\n\n", selected.role.to_uppercase());

    for path in selected.documents {
        let body = read_document(path)?;

        if selected.list {
            output.push_str(&format!("{path}\n"));
        } else {
            output.push_str(&format!("## Source: {path}\n\n{}\n\n", body.trim_end()));
        }
    }

    Ok(output)
}

/// Verify all routes, even those outside the current task, and native bootstrap imports.
pub fn validate() -> Result<()> {
    let mut documents = Vec::new();
    append(&mut documents, COMMON);
    append(&mut documents, &[LEAD, WORKER]);
    append(&mut documents, &agent_routes::documents());

    for path in documents {
        read_document(path)?;
    }

    let claude = read_document("CLAUDE.md")?;

    if !claude.lines().any(|line| line.trim() == "@AGENTS.md") {
        return Err("CLAUDE.md must import the root contract with a line: @AGENTS.md".into());
    }

    let copilot = read_document(".github/copilot-instructions.md")?;

    if !copilot.contains("(../AGENTS.md)") {
        return Err(".github/copilot-instructions.md must link to (../AGENTS.md)".into());
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(render(args).map(|output| print!("{output}")))
}

pub fn run_check(args: &[String]) -> ExitCode {
    finish(if args.is_empty() {
        validate()
    } else {
        Err("usage: check-agent-context".into())
    })
}
