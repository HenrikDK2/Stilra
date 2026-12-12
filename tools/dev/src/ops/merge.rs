//! Squash-merge building blocks: the scratch worktree, squash/commit/land and the gate run.

use super::lead_git::{self, at, git, raw};
use crate::common::{Result, repo};
use regex_lite::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRATCH: &str = ".target/lead/gate-wt";
const DEV_ENV_INPUTS: &str = r"(?m)^(flake\.nix|flake\.lock|nix/|scripts/dev/mold-linker)";

/// The tree to squash and gate in: the lead tree, or the scratch worktree reset to `base`.
pub fn open_work(base: &str, in_place: bool) -> Result<PathBuf> {
    let root = repo::root();

    if in_place {
        return Ok(root.to_path_buf());
    }

    let path = root.join(SCRATCH);
    git(&["worktree", "prune"])?;

    if path.join(".git").exists() {
        at(&path, &["checkout", "-q", "-f", "--detach", base])?;
        at(&path, &["clean", "-fdq"])?;
    } else {
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.parent().unwrap_or(root)).map_err(|error| error.to_string())?;
        git(&[
            "worktree",
            "add",
            "-q",
            "--detach",
            &path.to_string_lossy(),
            base,
        ])?;
        seed_target(&path);
    }

    Ok(path)
}

/// Seed the worktree's own `.target` (the sandbox requires it) with the lead build cache.
fn seed_target(path: &Path) {
    let source = repo::root().join(".target");
    let _ = fs::create_dir_all(path.join(".target"));
    let Ok(entries) = fs::read_dir(&source) else {
        return;
    };

    for entry in entries.flatten() {
        if ["lead", "logs", "gate-cache"].contains(&entry.file_name().to_string_lossy().as_ref()) {
            continue;
        }

        let _ = Command::new("cp")
            .args(["-a", "--reflink=auto"])
            .arg(entry.path())
            .arg(path.join(".target"))
            .status();
    }
}

/// Stage the squash in `work`; returns a conflict message or `None`.
pub fn squash(work: &Path, branch: &str) -> Result<Option<String>> {
    if raw(work, &["merge", "--squash", &format!("origin/{branch}")])
        .status
        .success()
    {
        return Ok(None);
    }

    let files = at(work, &["diff", "--name-only", "--diff-filter=U"])?;
    at(work, &["reset", "--hard", "HEAD"])?;
    let shown: Vec<&str> = files.split_whitespace().take(6).collect();

    let list = if shown.is_empty() {
        "merge".to_string()
    } else {
        shown.join(", ")
    };

    Ok(Some(format!("conflict in {list}; tree restored")))
}

pub fn commit(work: &Path, text: &str) -> Result<String> {
    lead_git::commit(work, text)
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(9)]
}

/// Bring the gated squash stack `base..sha` onto the lead branch.
pub fn land(sha: &str, base: &str, work: Option<&Path>) -> Result<()> {
    if !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return Err(format!(
            "lead tree has tracked changes; gated squash kept as {} (cherry-pick it)",
            short(sha)
        ));
    }

    let head = git(&["rev-parse", "HEAD"])?;

    if head == base {
        git(&["merge", "--ff-only", "-q", sha])?;

        return Ok(());
    }

    let moved: Vec<String> = git(&["diff", "--name-only", base, &head])?
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let other: Vec<&String> = moved
        .iter()
        .filter(|path| path.as_str() != repo::HANDOFF)
        .collect();

    if let Some(first) = other.first() {
        let touched = git(&["diff", "--name-only", base, sha])?;
        let overlap = touched
            .split_whitespace()
            .any(|path| moved.iter().any(|m| m == path));

        let Some(work) = work.filter(|_| !overlap) else {
            return Err(format!(
                "lead branch moved beyond handoff commits ({first}); re-run, gated {}",
                short(sha)
            ));
        };

        return land(&rebased(work, base, &head, sha)?, &head, None);
    }

    if !raw(repo::root(), &["cherry-pick", &format!("{base}..{sha}")])
        .status
        .success()
    {
        let _ = raw(repo::root(), &["cherry-pick", "--abort"]);

        return Err(format!(
            "cherry-pick of gated {} onto moved lead branch failed; aborted",
            short(sha)
        ));
    }

    Ok(())
}

/// Main moved by commits that leave the squash's files alone: replay it, re-run lint only.
fn rebased(work: &Path, base: &str, head: &str, sha: &str) -> Result<String> {
    at(work, &["checkout", "-q", "-f", "--detach", head])?;

    if !raw(work, &["cherry-pick", &format!("{base}..{sha}")])
        .status
        .success()
    {
        let _ = raw(work, &["cherry-pick", "--abort"]);

        return Err(format!(
            "rebase of gated {} onto moved lead branch failed; re-run",
            short(sha)
        ));
    }

    let new = at(work, &["rev-parse", "HEAD"])?;
    let (code, output) = gate(work, &["tests".to_string(), "journey".to_string()])?;
    let (passes, report) = verdict(code, &output);

    if !passes {
        println!("{}", report.join("\n"));

        return Err(format!(
            "lint failed on {} rebased onto {}; nothing landed ({})",
            short(sha),
            short(head),
            short(&new)
        ));
    }

    println!(
        "main moved ({}..{}): rebased {} -> {}, lint ok",
        short(base),
        short(head),
        short(sha),
        short(&new)
    );

    Ok(new)
}

/// POSIX-style word splitting of `STILRA_MERGE_GATE` (quotes and backslashes).
fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    let mut chars = text.chars();

    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, '\'' | '"') => {
                quote = Some(c);
                started = true;
            }
            (Some(q), _) if c == q => quote = None,
            (None | Some('"'), '\\') => {
                if let Some(next) = chars.next() {
                    current.push(next);
                    started = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            _ => {
                current.push(c);
                started = true;
            }
        }
    }

    if started {
        words.push(current);
    }

    words
}

/// Run the changed-scope gate in `work`; returns (exit code, output).
pub fn gate(work: &Path, skips: &[String]) -> Result<(i32, String)> {
    let root = repo::root();
    let gating = root.join(".target/lead/gating");
    fs::create_dir_all(gating.parent().unwrap_or(root)).map_err(|error| error.to_string())?;
    fs::write(&gating, format!("{}\n", std::process::id())).map_err(|error| error.to_string())?;
    let mut command = split_words(&std::env::var("STILRA_MERGE_GATE").unwrap_or_default());

    if command.is_empty() {
        let mut wrapper = "scripts/dev/dev".to_string();
        let inputs = Regex::new(DEV_ENV_INPUTS).map_err(|error| error.to_string())?;

        // The cached dev env is keyed on these inputs; use the worktree's own when they changed.
        if work != root && !inputs.is_match(&at(work, &["diff", "--name-only", "HEAD~"])?) {
            wrapper = root.join(&wrapper).to_string_lossy().to_string();
        }

        command = vec![wrapper, "just".into(), "gate".into(), "--changed".into()];

        for skip in skips {
            command.extend(["--skip".to_string(), skip.clone()]);
        }
    }

    let mut child = Command::new(&command[0]);
    child.args(&command[1..]).current_dir(work);

    if work != root {
        child.env_remove("CARGO_TARGET_DIR"); // the sandbox wants the worktree's own .target
    }

    let done = child.output();
    let _ = fs::remove_file(&gating);
    let done = done.map_err(|error| format!("{}: {error}", command[0]))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );

    Ok((done.status.code().unwrap_or(1), text.trim().to_string()))
}

/// Judge a gate run: (passes, report lines). Any failed stage blocks.
pub fn verdict(code: i32, text: &str) -> (bool, Vec<String>) {
    if code != 0 {
        let lines: Vec<String> = text
            .lines()
            .rev()
            .take(30)
            .map(str::to_string)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();

        return (
            false,
            if lines.is_empty() {
                vec!["gate FAILED, no output".to_string()]
            } else {
                lines
            },
        );
    }

    (
        true,
        vec![text.lines().next().unwrap_or("gate: no output").to_string()],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_gate_override_words() {
        assert_eq!(
            split_words(r#"a 'b c' "d e" f\ g"#),
            ["a", "b c", "d e", "f g"]
        );
    }

    #[test]
    fn any_failed_stage_blocks() {
        let text = "gate FAILED (changed): 9 s\n  journey  FAILED exit 1";
        let (passes, report) = verdict(1, text);

        assert!(!passes && report.len() == 2);
        assert_eq!(
            verdict(0, "gate ok (changed): 9 s").1,
            ["gate ok (changed): 9 s"]
        );
    }
}
