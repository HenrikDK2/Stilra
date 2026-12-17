//! Profiler gauges of a capture (`report.json` `gauges`) as batch metrics. They are veto-only:
//! a switch that raises idle wakeups, RSS growth, disk writes or the session score is a
//! regression whatever it gains elsewhere. Zero readings are left out, as the batch works on
//! log ratios and zero cannot regress.

use crate::common::json::Json;
use crate::stress_compare::Rows;
use std::fs;
use std::path::Path;

/// Veto metrics: process, key, label. `stilra` is the sum over every Stilra process.
pub const VETO: &[(&str, &str, &str)] = &[
    ("wm", "idle_wakeups_s", "wm idle wakeups/s"),
    ("wm", "idle_cpu_pct", "wm idle CPU % of a core"),
    ("wm", "rss_slope_kib_min", "wm RSS growth KiB/min"),
    ("wm", "write_mib_hour", "wm disk writes MiB/h"),
    (
        "stilra",
        "idle_wakeups_s",
        "all Stilra processes idle wakeups/s",
    ),
    ("stilra", "score", "all Stilra processes gauge score"),
];

fn process(name: &str) -> Option<&'static str> {
    match name {
        "stilra-wm" => Some("wm"),
        "stilra-panel" => Some("panel"),
        _ => None,
    }
}

fn number(row: &Json, key: &str) -> f64 {
    row.get(key).as_f64().unwrap_or(0.0)
}

/// Add the gauge values of `capture` to the `all` rows.
pub fn add_gauges(rows: &mut Rows, capture: &Path) {
    let text = fs::read_to_string(capture.join("report.json")).unwrap_or_default();
    let Ok(report) = Json::parse(&text) else {
        return;
    };
    let gauges = report.get("gauges");
    let idle = gauges.get("idle");
    let mut put = |process: &str, key: &'static str, value: f64| {
        if value > 0.0 && value.is_finite() {
            rows.entry((process.to_owned(), "all".to_owned()))
                .or_default()
                .insert(key, value);
        }
    };
    for row in idle.get("processes").items() {
        if process(row.get("name").as_str().unwrap_or("")) == Some("wm") {
            put("wm", "idle_wakeups_s", number(row, "wakeups_per_s"));
            put("wm", "idle_cpu_pct", number(row, "cpu_percent"));
        }
    }
    put(
        "stilra",
        "idle_wakeups_s",
        idle.get("processes")
            .items()
            .iter()
            .map(|row| number(row, "wakeups_per_s"))
            .sum(),
    );
    let all = gauges.get("all");
    for row in all.get("processes").items() {
        if process(row.get("name").as_str().unwrap_or("")) == Some("wm") {
            put(
                "wm",
                "rss_slope_kib_min",
                number(row, "rss_slope_kib_per_min"),
            );
            put(
                "wm",
                "write_mib_hour",
                number(row, "write_bytes_per_hour") / 1_048_576.0,
            );
        }
    }
    put("stilra", "score", number(all, "score_total"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_gauges_become_veto_values_and_zero_readings_are_left_out() {
        let dir = std::env::temp_dir().join(format!("gauges-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let wm = |wake: f64, slope: f64| {
            format!(
                "{{\"name\":\"stilra-wm\",\"wakeups_per_s\":{wake},\"cpu_percent\":0.5,\"rss_slope_kib_per_min\":{slope},\"write_bytes_per_hour\":2097152}}"
            )
        };
        let panel = "{\"name\":\"stilra-panel\",\"wakeups_per_s\":3,\"cpu_percent\":1}";
        fs::write(
            dir.join("report.json"),
            format!(
                "{{\"gauges\":{{\"idle\":{{\"processes\":[{},{panel}]}},\"all\":{{\"score_total\":7.5,\"processes\":[{}]}}}}}}",
                wm(2.0, 0.0),
                wm(2.0, 12.5)
            ),
        )
        .unwrap();
        let mut rows = Rows::new();
        add_gauges(&mut rows, &dir);
        let wm_all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(wm_all["idle_wakeups_s"], 2.0);
        assert_eq!(wm_all["idle_cpu_pct"], 0.5);
        assert_eq!(wm_all["rss_slope_kib_min"], 12.5);
        assert_eq!(wm_all["write_mib_hour"], 2.0);
        let total = &rows[&("stilra".to_owned(), "all".to_owned())];
        assert_eq!(total["idle_wakeups_s"], 5.0);
        assert_eq!(total["score"], 7.5);
        fs::write(
            dir.join("report.json"),
            "{\"gauges\":{\"idle\":{\"available\":false}}}",
        )
        .unwrap();
        let mut empty = Rows::new();
        add_gauges(&mut empty, &dir);
        assert!(empty.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
