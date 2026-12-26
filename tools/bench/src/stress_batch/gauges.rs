//! Profiler gauges of a capture (`report.json` `gauges`) as batch metrics. They are veto-only:
//! a switch that raises idle wakeups, RSS growth, disk writes or the session score is a
//! regression whatever it gains elsewhere. A measured zero is preserved.

use crate::common::json::Json;
use crate::stress_compare::Rows;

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

fn number(row: &Json, key: &str) -> Option<f64> {
    row.get(key).as_f64().filter(|value| value.is_finite())
}

/// Add the gauge values of `capture` to the `all` rows.
pub fn add_gauges(rows: &mut Rows, report: &Json) {
    let gauges = report.get("gauges");
    let idle = gauges.get("idle");
    let mut put = |process: &str, key: &'static str, value: Option<f64>| {
        if let Some(value) =
            value.filter(|value| value.is_finite() && (*value >= 0.0 || key == "rss_slope_kib_min"))
        {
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
        (!idle.get("processes").items().is_empty())
            .then(|| {
                idle.get("processes")
                    .items()
                    .iter()
                    .map(|row| number(row, "wakeups_per_s"))
                    .sum()
            })
            .flatten(),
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
                number(row, "write_bytes_per_hour").map(|bytes| bytes / 1_048_576.0),
            );
        }
    }
    put("stilra", "score", number(all, "score_total"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_gauges_distinguish_zero_readings_from_missing_fields() {
        let wm = |wake: f64, slope: f64| {
            format!(
                "{{\"name\":\"stilra-wm\",\"wakeups_per_s\":{wake},\"cpu_percent\":0.5,\"rss_slope_kib_per_min\":{slope},\"write_bytes_per_hour\":2097152}}"
            )
        };
        let panel = "{\"name\":\"stilra-panel\",\"wakeups_per_s\":3,\"cpu_percent\":1}";
        let report = Json::parse(&format!(
            "{{\"gauges\":{{\"idle\":{{\"processes\":[{},{panel}]}},\"all\":{{\"score_total\":7.5,\"processes\":[{}]}}}}}}",
            wm(2.0, 0.0), wm(2.0, 12.5)
        )).unwrap();
        let mut rows = Rows::new();
        add_gauges(&mut rows, &report);
        let wm_all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(wm_all["idle_wakeups_s"], 2.0);
        assert_eq!(wm_all["idle_cpu_pct"], 0.5);
        assert_eq!(wm_all["rss_slope_kib_min"], 12.5);
        assert_eq!(wm_all["write_mib_hour"], 2.0);
        let total = &rows[&("stilra".to_owned(), "all".to_owned())];
        assert_eq!(total["idle_wakeups_s"], 5.0);
        assert_eq!(total["score"], 7.5);
        let measured = Json::parse(
            r#"{"gauges":{"all":{"processes":[{"name":"stilra-wm","write_bytes_per_hour":0}]}}}"#,
        )
        .unwrap();
        let mut rows = Rows::new();
        add_gauges(&mut rows, &measured);
        let wm = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(wm["write_mib_hour"], 0.0);
        assert!(!wm.contains_key("rss_slope_kib_min"));
        let missing = Json::parse(r#"{"gauges":{"idle":{"available":false}}}"#).unwrap();
        let mut empty = Rows::new();
        add_gauges(&mut empty, &missing);
        assert!(empty.is_empty());
    }
}
