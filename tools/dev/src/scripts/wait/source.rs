//! What `wait` watches: Actions runs through `gh` and branch heads through `git`.

use std::process::Command;

/// One Actions run.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Run {
    pub id: String,
    pub workflow: String,
    pub branch: String,
    pub sha: String,
    pub status: String,
    pub conclusion: String,
}

/// What `wait` watches; `gh` and `git` live behind it so tests use a fake.
pub(super) trait Source {
    /// Recent Actions runs of all branches, newest first (one API call).
    fn runs(&mut self) -> Result<Vec<Run>, String>;
    /// The sha of `refs/heads/<branch>` on origin.
    fn remote_head(&mut self, branch: &str) -> Result<String, String>;
}

pub(super) struct Real;

fn capture(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{program} failed: {}", err.trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub(super) fn parse_runs(text: &str) -> Vec<Run> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.split('\t').map(str::to_string);
            Some(Run {
                id: f.next()?,
                workflow: f.next()?,
                branch: f.next()?,
                sha: f.next()?,
                status: f.next()?,
                conclusion: f.next()?,
            })
        })
        .collect()
}

impl Source for Real {
    fn runs(&mut self) -> Result<Vec<Run>, String> {
        let url = "repos/HenrikDK2/Stilra/actions/runs?per_page=100";
        let jq = r#".workflow_runs[] | [.id, .name, .head_branch, .head_sha[0:7], .status, (.conclusion // "none")] | @tsv"#;
        Ok(parse_runs(&capture("gh", &["api", url, "--jq", jq])?))
    }

    fn remote_head(&mut self, branch: &str) -> Result<String, String> {
        let name = format!("refs/heads/{branch}");
        let out = capture("git", &["ls-remote", "origin", &name])?;
        Ok(out.split_whitespace().next().unwrap_or("").to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tsv_runs() {
        let got = parse_runs("7\tPublish tools\tdev\tabc1234\tcompleted\tsuccess\nbad");
        assert_eq!(
            got,
            [Run {
                id: "7".into(),
                workflow: "Publish tools".into(),
                branch: "dev".into(),
                sha: "abc1234".into(),
                status: "completed".into(),
                conclusion: "success".into(),
            }]
        );
    }
}
