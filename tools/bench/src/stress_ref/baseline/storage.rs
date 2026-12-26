//! Schema and publication of a saved baseline.

use super::{Stored, check_same, check_shape};
use crate::common::json::Json;
use crate::stress_compare::{self, Rows};
use std::fs;
use std::path::{Path, PathBuf};

/// 2: totals count every visit of a repeated phase. 3: compose p50. 4: the final idle phase
/// outlasts the release of client buffer pages. Earlier baselines lack evidence that a comparison
/// needs, or measured another workload.
const SCHEMA: f64 = 5.0;

/// A full commit ID is the only accepted key: no separator or `..` can reach the path.
fn valid(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn directory(root: &Path, sha: &str) -> Option<PathBuf> {
    let parent = std::env::var_os("STILRA_STRESS_BASELINE_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(|| root.join(".target/stress-baseline"), PathBuf::from);
    valid(sha).then(|| parent.join(sha))
}

pub(super) fn encode(sha: &str, stored: &Stored) -> String {
    let strings = |v: &[String]| Json::Arr(v.iter().cloned().map(Json::Str).collect());
    let runs = stored.runs.iter().map(|rows| {
        let cells = rows.iter().flat_map(|((process, phase), metrics)| {
            metrics.iter().map(move |(metric, value)| {
                Json::Arr(vec![
                    Json::Str(process.clone()),
                    Json::Str(phase.clone()),
                    Json::Str((*metric).into()),
                    Json::Num(*value),
                ])
            })
        });
        Json::Arr(cells.collect())
    });
    Json::Obj(vec![
        ("schema".into(), Json::Num(SCHEMA)),
        ("revision".into(), Json::Str(sha.into())),
        ("profile".into(), Json::Str(stored.profile.clone())),
        ("args".into(), strings(&stored.args)),
        ("runs".into(), Json::Arr(runs.collect())),
        ("host".into(), Json::Str(stored.host.clone())),
        ("shape".into(), stored.shape.clone()),
    ])
    .write()
}

pub(super) fn decode(sha: &str, text: &str) -> Option<Stored> {
    let json = Json::parse(text).ok()?;
    if json.get("schema").as_f64() != Some(SCHEMA) || json.get("revision").as_str() != Some(sha) {
        return None;
    }

    let args = json
        .get("args")
        .items()
        .iter()
        .map(|a| a.as_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    let mut runs = Vec::new();
    for run in json.get("runs").items() {
        let mut rows = Rows::new();
        for cell in run.items() {
            let [process, phase, metric, value] = cell.items() else {
                return None;
            };
            // Unknown metric names (a newer schema) are skipped, not errors.
            let Some(metric) = stress_compare::metric_key(metric.as_str()?) else {
                continue;
            };

            let value = value.as_f64().filter(|value| value.is_finite())?;
            if rows
                .entry((process.as_str()?.to_owned(), phase.as_str()?.to_owned()))
                .or_default()
                .insert(metric, value)
                .is_some()
            {
                return None;
            }
        }

        runs.push(rows);
    }

    let host = json.get("host").as_str()?.to_owned();
    let shape = json.get("shape").clone();
    if host.is_empty() || shape.fields().is_empty() || !usable(&runs) {
        return None;
    }

    Some(Stored {
        host,
        shape,
        args,
        profile: json.get("profile").as_str()?.to_owned(),
        runs,
    })
}

/// The stored baseline of `sha`, when a complete one exists.
pub(super) fn load(root: &Path, sha: &str) -> Option<Stored> {
    let text = fs::read_to_string(directory(root, sha)?.join("metrics.json")).ok()?;
    decode(sha, &text)
}

/// Write atomically: a killed run never leaves a file `load` would accept.
pub(super) fn store(root: &Path, sha: &str, stored: &Stored) -> Result<PathBuf, String> {
    if !usable(&stored.runs) || stored.host.is_empty() || stored.shape.fields().is_empty() {
        return Err("baseline requires matching workload identity and two nonempty samples".into());
    }

    let dir = directory(root, sha).ok_or("baseline needs a full commit ID")?;
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("metrics.lock"))
        .map_err(|error| error.to_string())?;
    lock.lock().map_err(|error| error.to_string())?;
    let staging = dir.join(format!("metrics.{}.partial", std::process::id()));
    let target = dir.join("metrics.json");
    if let Some(prior) = load(root, sha) {
        check_same(&prior, &stored.args, &stored.profile, &stored.host)?;
        check_shape(&prior.shape, &stored.shape)?;
        return Ok(target);
    }

    fs::write(&staging, encode(sha, stored)).map_err(|e| e.to_string())?;
    fs::rename(staging, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

pub(super) fn usable(runs: &[Rows]) -> bool {
    runs.len() >= 2
        && runs.iter().all(|rows| {
            let mut values = rows
                .values()
                .flat_map(|metrics| metrics.values())
                .peekable();
            values.peek().is_some() && values.all(|value| value.is_finite())
        })
}
