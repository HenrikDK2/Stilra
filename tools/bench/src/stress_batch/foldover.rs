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

/// Move `extra`'s `run-NNN` directories behind the `planned` runs of `dir` and append their
/// rows to `design.json`.
pub fn append(dir: &Path, extra: &Path, rows: &[Run], planned: usize) -> Result<()> {
    for i in 0..rows.len() {
        let from = extra.join(format!("run-{:03}", i + 1));
        if from.is_dir() {
            fs::rename(&from, dir.join(format!("run-{:03}", planned + i + 1)))
                .map_err(|e| format!("move {}: {e}", from.display()))?;
        }
    }
    edit(dir, |fields| {
        for (key, value) in fields.iter_mut() {
            if key == "runs"
                && let Json::Arr(list) = value
            {
                list.extend(rows.iter().map(run_json));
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

/// `append` for the mirror half; `foldover_from` records where it starts.
pub fn merge(dir: &Path, extra: &Path, rows: &[Run], planned: usize) -> Result<()> {
    append(dir, extra, rows, planned)?;
    edit(dir, |fields| {
        fields.push(("foldover_from".into(), Json::Num(planned as f64)));
    })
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
        let biased = effect(&first, 0, false).unwrap().effect;
        let fixed = effect(&merged, 0, false).unwrap().effect;
        assert!((biased - truth).abs() > 1.0, "aliasing must bias {biased}");
        assert!(
            (fixed - truth).abs() < 1e-9,
            "foldover must recover {fixed}"
        );
    }
}
