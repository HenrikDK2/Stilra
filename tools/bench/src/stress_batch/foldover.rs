//! Automatic foldover: the mirror image of every screening row de-aliases main effects from
//! two-factor interactions. The extra runs join the first batch's directory so one report covers
//! both halves.

use super::design::{Run, run_json, shuffle};
use crate::common::Result;
use crate::common::json::Json;
use std::fs;
use std::path::Path;

/// The mirror of every non-center row of `runs` (waves included, so the halves stay balanced), shuffled.
pub fn rows(runs: &[Run], seed: u64) -> Vec<Run> {
    let mut mirrored: Vec<Run> = Vec::new();
    for run in runs.iter().filter(|r| !r.center) {
        mirrored.push(Run {
            on: run.on.iter().map(|v| !v).collect(),
            center: false,
            pair: None,
        });
    }
    shuffle(&mut mirrored, seed ^ 0xF01D);
    mirrored
}

/// Append `rows` to `design.json` before they run, so a crash mid-round keeps the plan (the
/// runs that never finished read as failed). Returns the number of rows planned before.
pub fn plan(dir: &Path, rows: &[Run]) -> Result<usize> {
    let mut before = 0;
    edit(dir, |fields| {
        for (key, value) in fields.iter_mut() {
            if key == "runs"
                && let Json::Arr(list) = value
            {
                before = list.len();
                list.extend(rows.iter().map(run_json));
            }
        }
    })?;
    Ok(before)
}

/// Move `extra`'s `run-NNN` directories behind the `planned` runs of `dir`, and record each
/// run's wall time and failure kind from `extra`'s manifest in its design row.
pub fn adopt(dir: &Path, extra: &Path, count: usize, planned: usize) -> Result<()> {
    for i in 0..count {
        let from = extra.join(format!("run-{:03}", i + 1));
        if from.is_dir() && extra != dir {
            fs::rename(&from, dir.join(format!("run-{:03}", planned + i + 1)))
                .map_err(|e| format!("move {}: {e}", from.display()))?;
        }
    }
    note(dir, extra, planned)
}

/// Copy `seconds` and `failure_kind` of the manifest's runs into design rows `offset..`.
pub fn note(dir: &Path, manifest_dir: &Path, offset: usize) -> Result<()> {
    let path = manifest_dir.join("manifest.json");
    let text = fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let manifest = Json::parse(&text)?;
    edit(dir, |fields| {
        for (key, value) in fields.iter_mut() {
            let Json::Arr(list) = value else { continue };
            if key != "runs" {
                continue;
            }
            for record in manifest.get("runs").items() {
                let Some(index) = record
                    .get("index")
                    .as_f64()
                    .filter(|index| *index >= 1.0 && index.fract() == 0.0)
                else {
                    continue;
                };

                let Some(Json::Obj(row)) = list.get_mut(offset.saturating_add(index as usize - 1))
                else {
                    continue;
                };

                row.retain(|(k, _)| !matches!(k.as_str(), "seconds" | "failure_kind" | "success"));
                row.push(("seconds".into(), record.get("seconds").clone()));
                row.push(("success".into(), record.get("success").clone()));
                if let Some(kind) = record.get("failure_kind").as_str() {
                    row.push(("failure_kind".into(), Json::Str(kind.into())));
                }
            }
        }
    })
}

/// Rewrite `design.json` after `change` edits its top-level fields.
pub fn edit(dir: &Path, change: impl FnOnce(&mut Vec<(String, Json)>)) -> Result<()> {
    let path = dir.join("design.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("design.json: {e}"))?;
    let Json::Obj(mut fields) = Json::parse(&text)? else {
        return Err("design.json is not an object".into());
    };
    change(&mut fields);
    fs::write(&path, Json::Obj(fields).write()).map_err(|e| e.to_string())
}

/// Plan the mirror half in `design.json`; `foldover_from` records where it starts.
pub fn plan_mirror(dir: &Path, rows: &[Run]) -> Result<usize> {
    let planned = plan(dir, rows)?;
    edit(dir, |fields| {
        fields.push(("foldover_from".into(), Json::Num(planned as f64)));
    })?;
    Ok(planned)
}

#[cfg(test)]
mod tests {
    use super::super::alias::tests::screen_obs;
    use super::super::analyze::effect;
    use super::super::design::{Kind, build};
    use super::*;

    #[test]
    fn mirror_rows_cancel_the_interaction_bias() {
        let design = build(Kind::Pb, 8, 2, 3).unwrap();
        let mirror = rows(&design, 3);
        assert_eq!(mirror.len(), 24, "one mirror per non-center row");
        let f = |s: &[f64]| 100.0 - 5.0 * s[0] + 6.0 * s[1] * s[2] - 3.0 * s[4];
        let first = screen_obs(&design, f);
        let mut merged = screen_obs(&design, f);
        merged.extend(screen_obs(&mirror, f));
        let truth = -10.0;
        let biased = effect(&first, 0).unwrap().effect;
        let fixed = effect(&merged, 0).unwrap().effect;
        assert!((biased - truth).abs() > 1.0, "aliasing must bias {biased}");
        assert!(
            (fixed - truth).abs() < 1e-9,
            "foldover must recover {fixed}"
        );
    }
}
