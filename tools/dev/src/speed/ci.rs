//! CI timings: for each workflow, its last successful staging run, from the GitHub jobs API.
//! Wall time runs from the first job start to the last job end; job time sums every job.

use super::rows::Row;
use std::process::Command;

const BRANCH: &str = "staging";

/// `owner/name` from `STILRA_SPEED_REPO`, else from the last two path parts of the origin URL.
fn repository() -> Option<String> {
    if let Ok(value) = std::env::var("STILRA_SPEED_REPO") {
        return Some(value);
    }

    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let parts: Vec<&str> = url.trim_end_matches(".git").rsplit('/').take(2).collect();

    (parts.len() == 2).then(|| format!("{}/{}", parts[1], parts[0]))
}

/// The lines `gh api ENDPOINT --jq FILTER` prints.
fn gh(endpoint: &str, filter: &str) -> Result<Vec<String>, String> {
    let output = Command::new("gh")
        .args(["api", endpoint, "--jq", filter])
        .output()
        .map_err(|e| format!("gh: {e}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect())
}

/// Wall seconds and summed job seconds from `start<TAB>end` epoch lines.
pub fn totals(lines: &[String]) -> Option<(f64, f64, usize)> {
    let spans: Vec<(f64, f64)> = lines
        .iter()
        .filter_map(|line| {
            let (start, end) = line.split_once('\t')?;

            Some((start.parse().ok()?, end.parse().ok()?))
        })
        .collect();
    let first = spans.iter().map(|s| s.0).reduce(f64::min)?;
    let last = spans.iter().map(|s| s.1).reduce(f64::max)?;

    Some((
        last - first,
        spans.iter().map(|s| s.1 - s.0).sum(),
        spans.len(),
    ))
}

fn workflow_rows(repo: &str, id: &str, name: &str) -> Vec<Row> {
    let metric = format!("ci {BRANCH} {name}");
    let runs = format!(
        "repos/{repo}/actions/workflows/{id}/runs?branch={BRANCH}&status=success&per_page=1"
    );
    let run = match gh(&runs, ".workflow_runs[0].id // empty") {
        Ok(lines) => lines.into_iter().next(),
        Err(error) => return vec![Row::failed(metric, error)],
    };
    let Some(run) = run else {
        return vec![Row::failed(metric, "no successful run")];
    };
    let jobs = format!("repos/{repo}/actions/runs/{run}/jobs?per_page=100&filter=latest");
    let filter = r#".jobs[] | select(.started_at != null and .completed_at != null) | "\(.started_at | fromdateiso8601)\t\(.completed_at | fromdateiso8601)""#;

    match gh(&jobs, filter).map(|lines| totals(&lines)) {
        Ok(Some((wall, summed, count))) => vec![
            Row::new(
                format!("{metric} wall"),
                wall,
                format!("run {run}, {count} jobs"),
            ),
            Row::new(
                format!("{metric} job-time"),
                summed,
                format!("run {run}, {:.1} job-minutes", summed / 60.0),
            ),
        ],
        Ok(None) => vec![Row::failed(
            metric,
            format!("run {run} has no finished jobs"),
        )],
        Err(error) => vec![Row::failed(metric, error)],
    }
}

/// Wall and job time of the last successful staging run of every active workflow.
pub fn measure() -> Vec<Row> {
    let Some(repo) = repository() else {
        return vec![Row::failed("ci", "cannot resolve the repository")];
    };
    let listing = gh(
        &format!("repos/{repo}/actions/workflows?per_page=100"),
        r#".workflows[] | select(.state == "active") | "\(.id)\t\(.name)""#,
    );

    match listing {
        Ok(lines) => lines
            .iter()
            .filter_map(|line| line.split_once('\t'))
            .flat_map(|(id, name)| workflow_rows(&repo, id, name))
            .collect(),
        Err(error) => vec![Row::failed("ci", error)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_span_first_start_to_last_end() {
        let lines = ["100\t160".to_string(), "130\t200".to_string()];
        let (wall, summed, count) = totals(&lines).unwrap();

        assert!((wall - 100.0).abs() < f64::EPSILON);
        assert!((summed - 130.0).abs() < f64::EPSILON);
        assert_eq!(count, 2);
        assert!(totals(&[]).is_none());
    }
}
