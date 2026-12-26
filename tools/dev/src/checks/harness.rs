//! Validate the pinned agent harness and the consumer's project overlays.
mod profiles;

use crate::common::{Result, finish, repo};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const BASE: &str = ".agent-harness";
const ROLES: &[&str] = &["lead", "worker", "reviewer", "runner", "scout"];
const RESTORE: &str = "git submodule update --init -- .agent-harness";
const AGENT: &str = ".agent-harness/bin/agent";
const UPDATE: &str = ".agent-harness/install.sh --update";

const PROVIDER_SHIM_LIMIT: usize = 20;
const AGENT_DOC_LIMIT: usize = 400;
const PROVIDER_DIRS: &[&str] = &[".claude", ".opencode"];
const AGENTS_DIR: &str = "docs/agents";

fn collect_markdown(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort_unstable();

    for path in paths {
        if path.is_dir() && !path.is_symlink() {
            collect_markdown(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            out.push(path);
        }
    }
}

fn check_word_cap(root: &Path, dir: &str, limit: usize, reason: &str, problems: &mut Vec<String>) {
    let base = root.join(dir);
    if !base.is_dir() {
        return;
    }

    let mut files = Vec::new();
    collect_markdown(&base, &mut files);

    for full in files {
        let rel = full.strip_prefix(root).unwrap_or(&full);
        // The pinned harness exempts its own workflows in tests/check-harness.
        if rel.starts_with(".agent-harness/docs/agents/workflows") {
            continue;
        }

        let rel = rel.display();
        match std::fs::read_to_string(&full) {
            Ok(text) => {
                let words = text.split_whitespace().count();
                if words > limit {
                    problems.push(format!("{rel}: {words} words (limit {limit}); {reason}"));
                }
            }
            Err(error) => problems.push(format!("{rel}: cannot read: {error}")),
        }
    }
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| format!("{BASE}: git {args:?}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{BASE}: git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn checkout(root: &Path) -> Result<()> {
    let base = root.join(BASE);
    if !base.join(".git").exists() || base.is_symlink() {
        return Err(format!(
            "{BASE}: missing submodule checkout, run `{RESTORE}`"
        ));
    }
    let entry = git(root, &["ls-files", "--stage", "--", BASE])?;
    let head = git(&base, &["rev-parse", "HEAD"])?;
    if entry != format!("160000 {head} 0\t{BASE}") {
        return Err(format!(
            "{BASE}: checkout differs from the index pin, run `{RESTORE}`"
        ));
    }
    if !git(
        &base,
        &["status", "--porcelain", "--untracked-files=normal"],
    )?
    .is_empty()
    {
        return Err(format!(
            "{BASE}: local edits found, put project changes under {AGENTS_DIR}"
        ));
    }
    Ok(())
}

/// Ask the harness itself: its doctor compares the installed OpenCode plugin, shell permissions and
/// `bin/` shims with the pinned checkout.
fn doctor(root: &Path, problems: &mut Vec<String>) {
    let output = Command::new(root.join(AGENT))
        .args(["harness", "doctor"])
        .current_dir(root)
        .output();
    let output = match output {
        Ok(output) if output.status.success() => return,
        Ok(output) => output,
        Err(error) => {
            problems.push(format!("{AGENT} harness doctor: cannot run: {error}"));
            return;
        }
    };
    problems.push(format!(
        "{AGENT} harness doctor found drift, run `{UPDATE}` or restore the files:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ));
}

fn overlays(root: &Path, problems: &mut Vec<String>) {
    let project = "docs/agents/rules/project.md";
    if !std::fs::read_link(root.join("CLAUDE.md")).is_ok_and(|path| path == Path::new("AGENTS.md"))
    {
        problems.push("CLAUDE.md must link to AGENTS.md".into());
    }
    let entry = std::fs::read_to_string(root.join("AGENTS.md"));
    if !entry.as_deref().is_ok_and(|text| {
        text.split_once("## Project extensions")
            .is_some_and(|(before, after)| {
                before.contains(".agent-harness/docs/agents/rules/shared.md")
                    && after.contains(project)
            })
    }) {
        problems.push(
            "AGENTS.md must load shared harness rules before Project extensions and project rules"
                .into(),
        );
    }
    if !root.join(project).is_file() {
        problems.push(format!("{project}: missing project rules"));
    }
    let mut docs = Vec::new();
    collect_markdown(&root.join(AGENTS_DIR), &mut docs);
    for path in docs {
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let name = rel.to_string_lossy();
        let role = name
            .strip_prefix("docs/agents/roles/")
            .and_then(|s| s.strip_suffix(".md"));
        let allowed = name == "docs/agents/README.md"
            || name == project
            || name.starts_with("docs/agents/checklists/")
            || role.is_some_and(|r| ROLES.contains(&r));
        let copied = std::fs::read(root.join(BASE).join(rel))
            .is_ok_and(|base| std::fs::read(&path).is_ok_and(|local| local == base));
        if !allowed || copied || path.is_symlink() {
            problems.push(format!("{name}: keep only project-specific overlays here"));
        }
    }
}

pub fn problems_in(root: &Path) -> Vec<String> {
    let mut problems = Vec::new();

    for dir in PROVIDER_DIRS {
        check_word_cap(
            root,
            dir,
            PROVIDER_SHIM_LIMIT,
            "provider folders hold settings/shims only",
            &mut problems,
        );
    }

    check_word_cap(
        root,
        AGENTS_DIR,
        AGENT_DOC_LIMIT,
        "keep agent docs concise (<= 400 words)",
        &mut problems,
    );

    match checkout(root) {
        Ok(()) => doctor(root, &mut problems),
        Err(error) => {
            problems.push(error);
            if !root.join(BASE).join(".git").exists() {
                return problems;
            }
        }
    }
    check_word_cap(
        root,
        ".agent-harness/docs/agents",
        AGENT_DOC_LIMIT,
        "keep harness docs concise (<= 400 words)",
        &mut problems,
    );
    overlays(root, &mut problems);
    profiles::check(root, &mut problems);
    problems
}

pub fn problems() -> Vec<String> {
    problems_in(repo::root())
}

pub fn check() -> Result<()> {
    let found = problems();
    if found.is_empty() {
        Ok(())
    } else {
        Err(found.join("\n"))
    }
}

pub fn run(args: &[String]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("usage: check-harness");
        return ExitCode::from(2);
    }
    finish(check())
}
