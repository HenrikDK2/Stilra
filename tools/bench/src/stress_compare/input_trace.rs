//! Per-stage and end-to-end input latency (`gauges.input_trace` of `profiler.json`) as `all`
//! rows of the wm process. Without a flip the trace ends at render submit, and headless or
//! fake-KMS numbers are simulated: the labels say so. Lower is better.

use super::table::Rows;
use crate::common::json::Json;
use std::fs;
use std::path::Path;

/// Every input-trace metric: key and label, keyboard then mouse, each end to end then by stage.
pub(crate) const METRICS: &[(&str, &str)] = &[
    (
        "kb_e2e_p50_ms",
        "keyboard input end-to-end p50 ms (simulated)",
    ),
    (
        "kb_e2e_p99_ms",
        "keyboard input end-to-end p99 ms (simulated)",
    ),
    (
        "kb_read_p50_ms",
        "keyboard read to dispatch p50 ms (simulated)",
    ),
    (
        "kb_read_p99_ms",
        "keyboard read to dispatch p99 ms (simulated)",
    ),
    (
        "kb_commit_p50_ms",
        "keyboard dispatch to client commit p50 ms (simulated)",
    ),
    (
        "kb_commit_p99_ms",
        "keyboard dispatch to client commit p99 ms (simulated)",
    ),
    (
        "kb_start_p50_ms",
        "keyboard commit to render start p50 ms (simulated)",
    ),
    (
        "kb_start_p99_ms",
        "keyboard commit to render start p99 ms (simulated)",
    ),
    (
        "kb_render_p50_ms",
        "keyboard render to submit p50 ms (simulated)",
    ),
    (
        "kb_render_p99_ms",
        "keyboard render to submit p99 ms (simulated)",
    ),
    (
        "kb_present_p50_ms",
        "keyboard submit to present p50 ms (simulated)",
    ),
    (
        "kb_present_p99_ms",
        "keyboard submit to present p99 ms (simulated)",
    ),
    (
        "mouse_e2e_p50_ms",
        "mouse input end-to-end p50 ms (simulated)",
    ),
    (
        "mouse_e2e_p99_ms",
        "mouse input end-to-end p99 ms (simulated)",
    ),
    (
        "mouse_read_p50_ms",
        "mouse read to dispatch p50 ms (simulated)",
    ),
    (
        "mouse_read_p99_ms",
        "mouse read to dispatch p99 ms (simulated)",
    ),
    (
        "mouse_commit_p50_ms",
        "mouse dispatch to client commit p50 ms (simulated)",
    ),
    (
        "mouse_commit_p99_ms",
        "mouse dispatch to client commit p99 ms (simulated)",
    ),
    (
        "mouse_start_p50_ms",
        "mouse commit to render start p50 ms (simulated)",
    ),
    (
        "mouse_start_p99_ms",
        "mouse commit to render start p99 ms (simulated)",
    ),
    (
        "mouse_render_p50_ms",
        "mouse render to submit p50 ms (simulated)",
    ),
    (
        "mouse_render_p99_ms",
        "mouse render to submit p99 ms (simulated)",
    ),
    (
        "mouse_present_p50_ms",
        "mouse submit to present p50 ms (simulated)",
    ),
    (
        "mouse_present_p99_ms",
        "mouse submit to present p99 ms (simulated)",
    ),
];

/// Stage JSON keys in the order of the metric names above (`None`: end to end).
const STAGES: [(&str, Option<&str>); 6] = [
    ("e2e", None),
    ("read", Some("read_to_dispatch")),
    ("commit", Some("dispatch_to_commit")),
    ("start", Some("commit_to_render")),
    ("render", Some("render_to_submit")),
    ("present", Some("submit_to_present")),
];

/// The name of metric `index` of `METRICS` as a static key.
fn key(index: usize) -> &'static str {
    METRICS[index].0
}

/// Add the wm input-trace rows of a capture's `profiler.json` to its `all` row; an unobserved
/// stage adds nothing.
pub(crate) fn add(rows: &mut Rows, capture: &Path) {
    let text = fs::read_to_string(capture.join("profiler.json")).unwrap_or_default();
    let Ok(json) = Json::parse(&text) else { return };
    let trace = json.get("gauges").get("input_trace");
    let entry = rows.entry(("wm".into(), "all".into())).or_default();
    let mut index = 0;

    for device in ["keyboard", "mouse"] {
        for (_, stage) in STAGES {
            let node = match stage {
                None => trace.get(device).get("end_to_end"),
                Some(stage) => trace.get(device).get("stages").get(stage),
            };

            for percentile in ["p50_ns", "p99_ns"] {
                if let Some(ns) = node.get(percentile).as_f64()
                    && ns > 0.0
                {
                    entry.insert(key(index), ns / 1e6);
                }

                index += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_trace_becomes_millisecond_rows_and_unobserved_stages_are_left_out() {
        let dir = std::env::temp_dir().join(format!("input-trace-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("profiler.json"),
            r#"{"gauges":{"input_trace":{"simulated":true,"end":"render-submit",
            "keyboard":{"end_to_end":{"n":2,"p50_ns":4000000,"p99_ns":9000000},
            "stages":{"render_to_submit":{"n":2,"p50_ns":1500000,"p99_ns":2500000},
            "submit_to_present":{"n":0,"p50_ns":null,"p99_ns":null}}},
            "mouse":{"end_to_end":{"n":1,"p50_ns":3000000,"p99_ns":3000000},"stages":{}}}}}"#,
        )
        .unwrap();
        let mut rows = Rows::new();
        add(&mut rows, &dir);
        let _ = fs::remove_dir_all(&dir);
        let all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(all["kb_e2e_p50_ms"], 4.0);
        assert_eq!(all["kb_e2e_p99_ms"], 9.0);
        assert_eq!(all["kb_render_p50_ms"], 1.5);
        assert_eq!(all["mouse_e2e_p99_ms"], 3.0);
        assert!(!all.contains_key("kb_present_p50_ms"));
        assert!(!all.contains_key("mouse_read_p99_ms"));
        assert_eq!(all.len(), 6);
    }

    #[test]
    fn metric_names_follow_the_row_order() {
        assert_eq!(METRICS.len(), 2 * STAGES.len() * 2);
        assert!(METRICS[0].0.starts_with("kb_e2e") && METRICS[12].0.starts_with("mouse_e2e"));
    }
}
