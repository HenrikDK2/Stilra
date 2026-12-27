//! Metrics a batch reports per process, and steady-state values read from a capture.

use super::stats::median;
use crate::common::json::Json;
use crate::stress_compare::{Rows, Visits};

/// Selectable primary metrics: name, process, key, label. `wm+panel` is the session total.
pub const PRIMARY: &[(&str, &str, &str, &str)] = &[
    ("cpu-s", "wm+panel", "cpu_s", "wm+panel CPU s"),
    ("cpu-s", "wm", "cpu_s", "wm CPU s"),
    ("cpu-s", "panel", "cpu_s", "panel CPU s"),
    (
        "instructions",
        "wm+panel",
        "instructions_g",
        "wm+panel G instructions (user, perf)",
    ),
    ("instructions", "wm", "instructions_g", "wm G instructions"),
    (
        "instructions",
        "panel",
        "instructions_g",
        "panel G instructions",
    ),
    ("cpu-per-frame", "wm", "cpu_ms_per_frame", "wm CPU ms/frame"),
    (
        "cpu-per-frame",
        "panel",
        "cpu_ms_per_frame",
        "panel CPU ms/frame",
    ),
    (
        "cpu-per-commit",
        "wm",
        "cpu_ms_per_commit",
        "wm CPU ms/commit",
    ),
    (
        "cpu-per-commit",
        "panel",
        "cpu_ms_per_commit",
        "panel CPU ms/commit",
    ),
    (
        "compose-p50",
        "wm",
        "compose_p50_ms",
        "wm compose p50 ms (sees slower frames that CPU s hides on a full core)",
    ),
];

/// Veto metrics, always reported: the worst phase as before, plus the steady-state median.
const VETO: &[(&str, &str, &str)] = &[
    ("wm", "lag_p95_ms", "wm input lag p95 ms (worst phase)"),
    ("wm", "lag_steady_ms", "wm input lag p95 ms (steady median)"),
    ("wm", "pss_mib", "wm PSS MiB (worst phase)"),
    ("wm", "pss_steady_mib", "wm PSS MiB (steady median)"),
    ("wm", "rss_steady_mib", "wm RSS MiB (steady median)"),
    ("wm", "vram_peak_mib", "wm VRAM MiB (peak)"),
    ("wm", "vram_end_mib", "wm VRAM MiB (end of run)"),
];

pub type Metric = (&'static str, &'static str, &'static str);

fn metric_set(primary: Option<&str>) -> Vec<Metric> {
    PRIMARY
        .iter()
        .filter(|(name, ..)| primary.is_none_or(|selected| *name == selected))
        .map(|(_, p, k, l)| (*p, *k, *l))
        .chain(VETO.iter().copied())
        .chain(super::gauges::VETO.iter().copied())
        .chain(super::owner::veto())
        .chain(super::contend::VETO.iter().copied())
        .collect()
}

pub fn metrics(metric: &str) -> Vec<Metric> {
    metric_set(Some(metric))
}

pub(super) fn all_metrics() -> Vec<Metric> {
    metric_set(None)
}

pub fn value(data: &Rows, process: &str, key: &str) -> Option<f64> {
    let get = |p: &str| {
        data.get(&(p.to_owned(), "all".to_owned()))
            .and_then(|m| m.get(key))
            .copied()
    };
    if process == "wm+panel" {
        get("wm").zip(get("panel")).map(|(a, b)| a + b)
    } else {
        get(process)
    }
}

/// Add wm steady-state values to the `all` row: the median over the phases after the first
/// (warm-up, when there are at least three) of end PSS, end RSS and lag p95.
pub fn add_steady(rows: &mut Rows, json: &Json) {
    let phases = json.get("phases").items();
    let skip = usize::from(phases.len() >= 3);
    let mut visits = Visits::default();
    let (mut pss, mut rss, mut lag) = (Vec::new(), Vec::new(), Vec::new());
    for (index, phase) in phases.iter().enumerate() {
        let phase_name = phase.get("name").as_str().unwrap_or("");
        let name = visits.name("", phase_name);

        // The static-screen phase measures idle cost; it says nothing of working-set size.
        if index < skip || phase_name == "idle" {
            continue;
        }

        let row = rows.get(&("wm".to_owned(), name));
        pss.extend(row.and_then(|m| m.get("pss_mib")).copied());
        lag.extend(row.and_then(|m| m.get("lag_p95_ms")).copied());
        rss.extend(
            phase
                .get("after")
                .get("rss_kib")
                .as_f64()
                .map(|k| k / 1024.0),
        );
    }
    let entry = rows.entry(("wm".into(), "all".into())).or_default();
    for (key, values) in [
        ("pss_steady_mib", pss),
        ("rss_steady_mib", rss),
        ("lag_steady_ms", lag),
    ] {
        if !values.is_empty() {
            entry.insert(key, median(&values));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_values_skip_the_warm_up_phase() {
        let dir = std::env::temp_dir().join(format!("steady-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let phase = |n: &str, rss: u32| {
            format!(
                "{{\"name\":\"{n}\",\"after\":{{\"rss_kib\":{}}}}}",
                rss * 1024
            )
        };
        std::fs::write(
            dir.join("stress.phases.json"),
            format!(
                "{{\"phases\":[{},{},{},{}]}}",
                phase("spawn", 900),
                phase("a", 300),
                phase("b", 320),
                phase("b", 310)
            ),
        )
        .unwrap();
        let mut rows = Rows::new();
        for (name, pss) in [
            ("spawn", 800.0),
            ("a", 400.0),
            ("b", 420.0),
            ("b #2", 410.0),
        ] {
            rows.insert(("wm".into(), name.into()), [("pss_mib", pss)].into());
        }

        let json =
            Json::parse(&std::fs::read_to_string(dir.join("stress.phases.json")).unwrap()).unwrap();
        add_steady(&mut rows, &json);
        let all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(all["pss_steady_mib"], 410.0);
        assert_eq!(all["rss_steady_mib"], 310.0);
        assert!(!all.contains_key("lag_steady_ms"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
