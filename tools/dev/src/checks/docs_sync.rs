//! Require a documentation companion for code changes; the lead reviews its relevance.

use crate::common::{Result, finish, git, process, repo};
use crate::ops::agent_routes;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;
use std::process::ExitCode;

const CODE_ROOTS: &[&str] = &[
    "packages", "libs", "tools", "nix", ".cargo", ".github", "tests", "benches",
];
const ROOT_CONFIG: &[&str] = &[
    ".envrc",
    ".gitignore",
    ".gitattributes",
    ".justfile",
    "Makefile",
    "Dockerfile",
    "rust-toolchain",
];

fn commit(reference: &str) -> Result<String> {
    git::output(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{reference}^{{commit}}"),
    ])
}

/// Merge-base of HEAD with the first of `references` that exists and shares history.
fn merge_base_with(references: &[&str]) -> Result<Option<(String, String)>> {
    let head = commit("HEAD")?;
    let existing = git::output(&["for-each-ref", "--format=%(refname)"])?;

    for reference in references {
        if !existing.lines().any(|name| name == *reference) {
            continue;
        }

        let target = commit(reference)?;
        let output = process::capture("git", &["merge-base", &target, &head])?;

        match output.status.code() {
            Some(0) => {
                let base = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok(Some((base, (*reference).to_string())));
            }
            Some(1) => continue,
            _ => {
                return Err(format!(
                    "git merge-base failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
        }
    }

    Ok(None)
}

const DEV_REF: &str = "refs/remotes/origin/dev";

fn is_shallow() -> bool {
    git::output(&["rev-parse", "--is-shallow-repository"]).is_ok_and(|out| out.trim() == "true")
}

fn fetch(args: &[&str]) -> bool {
    let mut full = vec!["fetch", "--quiet"];
    full.extend_from_slice(args);
    process::capture("git", &full).is_ok_and(|output| output.status.success())
}

/// Work targeting dev compares against origin/dev first, then main.
fn find_base() -> Result<Option<(String, String)>> {
    let mut order = vec![DEV_REF];
    order.extend(git::MAIN_REFS.iter().copied());
    let found = merge_base_with(&order)?;
    if found.is_some() || !is_shallow() {
        return Ok(found);
    }

    // Shallow clone without a common ancestor: deepen (bounded), then unshallow.
    for args in [
        &["--deepen=200", "origin", "dev", "main"][..],
        &["--unshallow", "origin", "dev", "main"][..],
    ] {
        if fetch(args)
            && let Some(found) = merge_base_with(&order)?
        {
            return Ok(Some(found));
        }
    }

    Ok(None)
}

fn default_base() -> Result<String> {
    match find_base()? {
        Some((base, reference)) => {
            eprintln!("check-docs-sync: base {base} (merge-base with {reference})");
            Ok(base)
        }
        None => Err(concat!(
            "No common baseline with origin/dev, main or origin/main; rerun check-docs-sync --base REF. ",
            "Use --base HEAD only to check working-tree changes."
        )
        .to_string()),
    }
}

fn changed_paths(base: &str) -> Result<BTreeSet<String>> {
    super::scope::changes::changed_since(base)?
        .into_iter()
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|path| format!("git returned a non-UTF-8 path: {path:?}"))
        })
        .collect()
}

/// Technique register entries are recorded by the perf tooling; they need no development-log entry.
const TECHNIQUE_REGISTER: &str = "tools/perf/techniques.toml";

fn needs_documentation(name: &str) -> bool {
    if name.ends_with(".md") || name.starts_with("docs/") || name == TECHNIQUE_REGISTER {
        return false;
    }

    let path = Path::new(name);
    let root = name.split('/').next().unwrap_or(name);
    let extension = path.extension().and_then(|extension| extension.to_str());

    CODE_ROOTS.contains(&root)
        || ROOT_CONFIG.contains(&name)
        || matches!(
            extension,
            Some(
                "rs" | "c"
                    | "h"
                    | "cpp"
                    | "hpp"
                    | "sh"
                    | "py"
                    | "js"
                    | "ts"
                    | "jsx"
                    | "tsx"
                    | "nix"
                    | "toml"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "lock"
                    | "glsl"
                    | "vert"
                    | "frag"
                    | "wgsl"
                    | "desktop"
                    | "service"
                    | "target"
            )
        )
}

fn project_documentation(name: &str) -> bool {
    let filename = Path::new(name).file_name().and_then(|name| name.to_str());
    let policy = name.starts_with("docs/agents/")
        || matches!(
            filename,
            Some("AGENTS.md" | "CLAUDE.md" | "GEMINI.md" | "LEAD.md" | "WORKER.md")
        );

    !policy && (name == "README.md" || (name.starts_with("docs/") && name.ends_with(".md")))
}

fn has_content(name: &str) -> Result<bool> {
    match std::fs::read_to_string(repo::root().join(name)) {
        Ok(text) => Ok(!text.trim().is_empty()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot inspect documentation {name}: {error}")),
    }
}

fn obligations(
    reference: Option<&str>,
    mut visit: impl FnMut(&str, &[&str], bool) -> Result<()>,
) -> Result<()> {
    let base = match reference {
        Some(reference) => commit(reference)?,
        None => default_base()?,
    };
    let changes = changed_paths(&base)?;

    if !changes.iter().any(|path| needs_documentation(path)) {
        return Ok(());
    }

    let mut companions = BTreeSet::new();

    for path in changes.iter().filter(|path| project_documentation(path)) {
        if has_content(path)? {
            companions.insert(path.as_str());
        }
    }

    for path in changes.iter().filter(|path| needs_documentation(path)) {
        let owners = agent_routes::for_path(path);
        let covered = companions.contains("docs/development/development-log.md")
            || owners.iter().any(|owner| companions.contains(owner))
            || (owners.is_empty()
                && (companions.contains("README.md")
                    || companions.contains("docs/development/architecture.md")));

        visit(path, &owners, covered)?;
    }
    Ok(())
}

fn check(reference: Option<&str>) -> Result<()> {
    obligations(reference, |path, owners, covered| {
        if covered {
            return Ok(());
        }
        Err(format!(
            "Code/build/config/test changes need a documentation update for {path}: \
             expected an owning guide ({}) or development log for internal work. \
             The lead reviews relevance.",
            owners.join(", ")
        ))
    })
}

pub fn run(args: &[String]) -> ExitCode {
    match args {
        [] => finish(check(None)),
        [flag, reference] if flag == "--base" => finish(check(Some(reference))),
        _ => {
            eprintln!("usage: check-docs-sync [--base REF]");
            ExitCode::from(2)
        }
    }
}
