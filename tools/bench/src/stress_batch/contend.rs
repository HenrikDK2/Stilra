//! Contention and scale scores of the stress journeys (`contend-*`, `scale-*`), read from the
//! per-phase rows of a capture. Veto-only, lower is better: wm input lag while a load runs,
//! how many times slower than the idle baseline it is, and input lag at scale. Whole-run frame
//! pacing and input-to-photon gauges of the same capture are scored by `owner`.

use crate::stress_compare::Rows;

/// Veto metrics: process, key, label.
pub const VETO: &[(&str, &str, &str)] = &[
    ("wm", "loaded_lag_ms", "wm input lag p95 ms under load"),
    (
        "wm",
        "load_slowdown_x",
        "wm input lag under load / baseline",
    ),
    ("wm", "scale_lag_ms", "wm input lag p95 ms at scale"),
];

fn lag(rows: &Rows, phase: &str) -> Option<f64> {
    let value = *rows
        .get(&("wm".to_owned(), phase.to_owned()))?
        .get("lag_p95_ms")?;
    (value > 0.0 && value.is_finite()).then_some(value)
}

/// Add the journey values to the wm `all` row. A run without those phases adds nothing.
pub fn add(rows: &mut Rows) {
    let loaded = lag(rows, "loaded");
    let slowdown = loaded.zip(lag(rows, "baseline")).map(|(l, b)| l / b);
    // The mixed run has a `spawn` phase and its own focus phases; only journeys are scale runs.
    let has = |phase: &str| rows.contains_key(&("wm".to_owned(), phase.to_owned()));
    let scale = if has("spawn") || has("baseline") {
        None
    } else {
        lag(rows, "focus")
    };
    if loaded.is_none() && scale.is_none() {
        return;
    }
    let entry = rows.entry(("wm".into(), "all".into())).or_default();
    for (key, value) in [
        ("loaded_lag_ms", loaded),
        ("load_slowdown_x", slowdown),
        ("scale_lag_ms", scale),
    ] {
        if let Some(value) = value {
            entry.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(phases: &[(&str, f64)]) -> Rows {
        let mut rows = Rows::new();
        for (name, value) in phases {
            rows.insert(
                ("wm".into(), (*name).into()),
                [("lag_p95_ms", *value)].into(),
            );
        }
        rows
    }

    #[test]
    fn load_phases_give_latency_and_slowdown() {
        let mut data = rows(&[("baseline", 4.0), ("loaded", 10.0)]);
        add(&mut data);
        let all = &data[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(all["loaded_lag_ms"], 10.0);
        assert_eq!(all["load_slowdown_x"], 2.5);
        assert!(!all.contains_key("scale_lag_ms"));
    }

    #[test]
    fn scale_lag_needs_a_journey_and_the_mixed_run_adds_nothing() {
        let mut journey = rows(&[("focus", 6.0)]);
        add(&mut journey);
        assert_eq!(
            journey[&("wm".to_owned(), "all".to_owned())]["scale_lag_ms"],
            6.0
        );
        let mut mixed = rows(&[("spawn", 1.0), ("focus", 6.0)]);
        add(&mut mixed);
        assert!(!mixed.contains_key(&("wm".to_owned(), "all".to_owned())));
    }
}
