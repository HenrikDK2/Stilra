//! A/B verdicts on synthetic repeats (`check_ab` of `scripts/profile/evaluate.py`): noise inside
//! a side is not a regression; a shift beyond it is; one run per side is unknown.

use super::verdict;
use crate::ab::compare_runs;
use crate::json::{Dict, Value};
use crate::py::{repr, str_of};
use std::collections::BTreeMap;

const P99: &str = "frame_p99_ns:HDMI";
const WAKES: &str = "wakes_per_s";
const MIN_PERCENT: f64 = 2.0;

fn runs(p99s: [f64; 5], wakes: [i64; 5]) -> Vec<BTreeMap<String, Value>> {
    p99s.into_iter()
        .zip(wakes)
        .map(|(p99, wake)| {
            BTreeMap::from([
                (P99.to_owned(), Value::Float(p99)),
                (WAKES.to_owned(), Value::Int(wake)),
            ])
        })
        .collect()
}

#[test]
fn ab_verdicts() {
    let base = runs(
        [8.0e6, 8.2e6, 7.9e6, 8.1e6, 8.0e6],
        [2400, 2450, 2380, 2420, 2410],
    );
    let noisy = runs(
        [8.1e6, 7.9e6, 8.2e6, 8.0e6, 8.1e6],
        [2410, 2440, 2390, 2400, 2430],
    );
    let slower = runs(
        [9.0e6, 9.2e6, 8.9e6, 9.1e6, 9.0e6],
        [1200, 1250, 1180, 1220, 1210],
    );
    let mut errors = Vec::new();
    let same = compare_runs(&base, &noisy, MIN_PERCENT);
    let shift = compare_runs(&base, &slower, MIN_PERCENT);
    let single = compare_runs(&base[..1], &slower[..1], MIN_PERCENT);

    let rows = same["rows"].items();
    let all_noise = rows.iter().all(|row| row["verdict"].s() == "within noise");

    if same["status"].s() != "pass" || rows.is_empty() || !all_noise {
        errors.push(format!("ab: noise flagged {}", repr(&same["rows"])));
    }

    let verdicts: Dict = shift["rows"]
        .items()
        .iter()
        .map(|row| (row["metric"].s().to_owned(), row["verdict"].clone()))
        .collect();
    let mut wanted = BTreeMap::from([(P99, "regression"), (WAKES, "improvement")]);
    let verdicts_match = verdicts.len() == wanted.len()
        && verdicts
            .iter()
            .all(|(metric, verdict)| wanted.remove(metric.as_str()) == verdict.as_str());

    if shift["status"].s() != "regression" || !verdicts_match {
        let shown = repr(&Value::Dict(verdicts));
        let status = str_of(&shift["status"]);
        errors.push(format!("ab: shift verdicts {shown} status {status}"));
    }

    let rows = single["rows"].items();

    if rows
        .iter()
        .any(|row| !row.has("significant") || !row["significant"].is_null())
    {
        errors.push("ab: a single run per side must report noise unknown".to_owned());
    }

    verdict("ab", &errors);
}
