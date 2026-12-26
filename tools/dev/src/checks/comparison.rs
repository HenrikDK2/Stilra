//! Resolve explicit CI revisions and local check comparisons consistently.
use crate::common::{Result, git, process};

pub(super) fn commit(reference: &str) -> Result<String> {
    git::output(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{reference}^{{commit}}"),
    ])
}

/// Merge-base of HEAD with the first of `references` that exists and shares history.
pub(super) fn merge_base_with(references: &[&str]) -> Result<Option<(String, String)>> {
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

/// CI can supply the previous push tip. Otherwise compare a feature branch with dev,
/// working edits with HEAD, or a clean dev tip with its parent.
pub(crate) fn check_base() -> Result<Option<String>> {
    let head = commit("HEAD")?;
    if let Some(revision) = std::env::var_os("STILRA_CHECK_BASE")
        && !revision.is_empty()
    {
        let base = commit(revision.to_str().ok_or("invalid STILRA_CHECK_BASE")?)?;
        if base != head {
            return Ok(Some(base));
        }
    }

    let refs = [
        "refs/remotes/origin/dev",
        "refs/heads/dev",
        git::MAIN_REFS[0],
        git::MAIN_REFS[1],
    ];
    if let Some((base, _)) = merge_base_with(&refs)?
        && head != base
    {
        return Ok(Some(base));
    }

    if !git::output(&[
        "status",
        "--porcelain",
        "--",
        "*.rs",
        "tools/scripts/checks/baselines/thin-crates.tsv",
    ])?
    .is_empty()
    {
        return Ok(Some(head));
    }

    Ok(commit("HEAD^").ok())
}
