//! Batch merge: one squash commit per branch stacked in the scratch worktree, one gate run.
//! On a gate failure it bisects by branch, drops the culprit, re-gates the rest and lands only
//! stacks a gate passed on the exact tree. Nothing ungated is landed or pushed.

use super::journal;
use super::lead_git::{at, git};
use super::merge::{commit, gate, land, open_work, squash, verdict};
use crate::common::{Result, repo};
use std::collections::BTreeMap;
use std::path::Path;

type Texts = BTreeMap<String, String>;
type Stacked = Vec<(String, String)>;

struct Passed {
    tree: Option<String>,
    report: Vec<String>,
}

/// Reset `work` to `base`, stack one squash per branch:
/// (stacked (branch, sha), skipped (branch, why)).
fn build(
    work: &Path,
    base: &str,
    branches: &[String],
    texts: &Texts,
) -> Result<(Stacked, Stacked)> {
    at(work, &["checkout", "-q", "-f", "--detach", base])?;
    at(work, &["clean", "-fdq"])?;
    let mut stacked = Vec::new();
    let mut skipped = Vec::new();

    for branch in branches {
        if let Some(reason) = squash(work, branch)? {
            skipped.push((branch.clone(), reason));
        } else if at(work, &["diff", "--cached", "--name-only"])?.is_empty() {
            skipped.push((
                branch.clone(),
                "nothing to merge (already in the lead branch)".to_string(),
            ));
        } else {
            stacked.push((branch.clone(), commit(work, &texts[branch])?));
        }
    }

    Ok((stacked, skipped))
}

fn leaf(branch: &str) -> &str {
    branch.rsplit('/').next().unwrap_or(branch)
}

/// Build and gate a stack: (passes, report lines, tree).
fn probe(
    work: &Path,
    base: &str,
    branches: &[String],
    texts: &Texts,
    skips: &[String],
) -> Result<(bool, Vec<String>, String)> {
    let (stacked, _) = build(work, base, branches, texts)?;
    let (code, output) = gate(work, skips)?;
    let (passes, report) = verdict(code, &output);
    let tree = at(work, &["rev-parse", "HEAD^{tree}"])?;
    let names: Vec<&str> = stacked.iter().map(|(branch, _)| leaf(branch)).collect();
    println!(
        "gate [{}]: {}",
        names.join(","),
        if passes { "ok" } else { "FAILED" }
    );

    Ok((passes, report, tree))
}

fn record_failure(failed: &mut Vec<(String, Vec<String>)>, branch: &str, report: Vec<String>) {
    match failed.iter_mut().find(|(name, _)| name == branch) {
        Some(slot) => slot.1 = report,
        None => failed.push((branch.to_string(), report)),
    }
}

type Failed = Vec<(String, Vec<String>)>;

/// Gate `branches` together, bisecting to the first failing branch until the rest pass.
fn bisect(
    work: &Path,
    base: &str,
    branches: &[String],
    texts: &Texts,
    skips: &[String],
) -> Result<(Vec<String>, Failed, Passed)> {
    let mut good: Vec<String> = Vec::new();
    let mut failed: Failed = Vec::new();
    let mut pending: Vec<String> = branches.to_vec();
    let mut passed = Passed {
        tree: None,
        report: Vec::new(),
    };

    while !pending.is_empty() {
        // Branches that conflict with the stack so far drop out before any gate runs.
        let all: Vec<String> = good.iter().chain(&pending).cloned().collect();
        let (_, skipped) = build(work, base, &all, texts)?;

        for (branch, reason) in &skipped {
            record_failure(&mut failed, branch, vec![reason.clone()]);
        }

        pending.retain(|branch| !skipped.iter().any(|(name, _)| name == branch));

        if pending.is_empty() {
            break;
        }

        let all: Vec<String> = good.iter().chain(&pending).cloned().collect();
        let (ok, mut report, tree) = probe(work, base, &all, texts, skips)?;

        if ok {
            good.append(&mut pending);
            passed = Passed {
                tree: Some(tree),
                report,
            };
            break;
        }

        let (mut low, mut high) = (0, pending.len());

        while high - low > 1 {
            let mid = usize::midpoint(low, high);
            let prefix: Vec<String> = good.iter().chain(&pending[..mid]).cloned().collect();
            let (ok, found, tree) = probe(work, base, &prefix, texts, skips)?;

            if ok {
                low = mid;
                passed = Passed {
                    tree: Some(tree),
                    report: found,
                };
            } else {
                high = mid;
                report = found;
            }
        }

        record_failure(&mut failed, &pending[high - 1], report);
        good.extend(pending[..low].iter().cloned());
        pending = pending[high..].to_vec();
    }

    Ok((good, failed, passed))
}

/// Journal each landed branch with its tag.
fn record(
    landed: &[(String, String)],
    texts: &Texts,
    tags: &BTreeMap<String, String>,
    suffix: &str,
) -> Result<()> {
    for (branch, sha) in landed {
        let subject: String = texts[branch]
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(70)
            .collect();
        let tag = tags
            .get(branch)
            .cloned()
            .unwrap_or_else(|| leaf(branch).to_string());
        journal::merged(
            repo::root(),
            &tag,
            &format!("{tag} MERGED {sha} ({subject}); gate ok{suffix}"),
        )?;
    }

    Ok(())
}

/// Gate, bisect, land and record `branches`; an error when any branch did not land.
pub fn stack(
    branches: &[String],
    texts: &Texts,
    base: &str,
    skips: &[String],
    tags: &BTreeMap<String, String>,
    note: &str,
) -> Result<()> {
    let work = open_work(base, false)?;
    let (good, failed, passed) = bisect(&work, base, branches, texts, skips)?;
    let mut landed: Vec<(String, String)> = Vec::new();

    if !good.is_empty() {
        let (stacked, _) = build(&work, base, &good, texts)?;

        if Some(at(&work, &["rev-parse", "HEAD^{tree}"])?) != passed.tree {
            return Err(
                "internal: rebuilt stack differs from the gated tree; nothing landed".to_string(),
            );
        }

        land(&stacked[stacked.len() - 1].1, base, Some(&work))?;
        let count = good.len().to_string();
        let shas = git(&["rev-list", "--reverse", "-n", &count, "HEAD"])?;

        for (branch, sha) in good.iter().zip(shas.split_whitespace()) {
            landed.push((branch.clone(), git(&["rev-parse", "--short", sha])?));
        }
    }

    let suffix = if note.is_empty() {
        String::new()
    } else {
        format!("; {note}")
    };

    record(&landed, texts, tags, &suffix)?;

    if !landed.is_empty() {
        git(&["push", "-q", "origin", "HEAD"])?;
        let names: Vec<String> = landed
            .iter()
            .map(|(branch, sha)| format!("{} {sha}", leaf(branch)))
            .collect();
        println!("merged {}", names.join(", "));
        println!(
            "{}",
            passed
                .report
                .iter()
                .skip(1)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    for (branch, report) in &failed {
        println!("FAILED {branch}:");
        println!(
            "{}",
            report
                .iter()
                .take(8)
                .map(|line| format!("  {line}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    if failed.is_empty() {
        return Ok(());
    }

    let why: Vec<String> = failed
        .iter()
        .map(|(branch, report)| {
            format!(
                "{branch}: {}",
                report
                    .first()
                    .map_or(String::new(), |line| line.chars().take(100).collect())
            )
        })
        .collect();

    Err(format!(
        "{} of {} branches did not land ({})",
        failed.len(),
        branches.len(),
        why.join("; ")
    ))
}
