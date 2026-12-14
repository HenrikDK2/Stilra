//! Require a documentation companion for code changes; the lead reviews its relevance.

use crate::common::{Result, finish, git, process, repo};
use crate::ops::agent_routes;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;
use std::process::ExitCode;

const CODE_ROOTS: &[&str] = &[
    "packages", "libs", "tools", "scripts", "nix", ".cargo", ".github", "tests", "benches",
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

fn default_base() -> Result<String> {
    let head = commit("HEAD")?;
    let references = git::output(&[
        "for-each-ref",
        "--format=%(refname)",
        "refs/heads/main",
        "refs/remotes/origin/main",
    ])?;

    for reference in ["refs/heads/main", "refs/remotes/origin/main"] {
        if !references.lines().any(|name| name == reference) {
            continue;
        }

        let target = commit(reference)?;
        let output = process::capture("git", &["merge-base", &target, &head])?;

        match output.status.code() {
            Some(0) => return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string()),
            Some(1) => continue,
            _ => {
                return Err(format!(
                    "git merge-base failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
        }
    }

    Err(concat!(
        "No common baseline with main or origin/main; rerun check-docs-sync --base REF. ",
        "Use --base HEAD only to check working-tree changes."
    )
    .to_string())
}

fn changed_paths(base: &str) -> Result<BTreeSet<String>> {
    let mut paths = BTreeSet::new();

    for args in [
        vec![
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "--name-only",
            "-z",
            base,
            "--",
        ],
        vec!["ls-files", "--others", "--exclude-standard", "-z", "--"],
    ] {
        let bytes = process::stdout("git", &args)?;

        for path in bytes
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
        {
            paths.insert(
                String::from_utf8(path.to_vec())
                    .map_err(|error| format!("git returned a non-UTF-8 path: {error}"))?,
            );
        }
    }

    Ok(paths)
}

fn needs_documentation(name: &str) -> bool {
    if name.ends_with(".md") || name.starts_with("docs/") {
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
    let policy = name.starts_with("docs/development/agents/")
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

fn check(reference: Option<&str>) -> Result<()> {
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

        if !covered {
            return Err(format!(
                "Code/build/config/test changes need a documentation update for {path}: \
                 expected an owning guide ({}) or development log for internal work. \
                 The lead reviews relevance.",
                owners.join(", ")
            ));
        }
    }

    Ok(())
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
