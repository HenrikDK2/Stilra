//! Owner gauges of `profiler.json` as batch veto metrics: input-to-photon per device type, frame
//! pacing, time to interactive and session transitions. Lower is better for every one. A
//! simulated-display capture (`stress --display sim`) reports its frame pacing as `sim_*` keys.

use crate::common::json::Json;
use crate::stress_compare::Rows;
use std::fs;
use std::path::Path;

/// How a gauge's number becomes a metric value.
#[derive(Clone, Copy)]
enum Unit {
    /// Nanoseconds to milliseconds.
    Ms,
    /// A count, plus one: the batch fits log ratios, and zero has none.
    CountPlusOne,
}

/// Metric key, label and where it sits in `gauges`.
type Row = (&'static str, &'static str, &'static [&'static str], Unit);

const ROWS: &[Row] = &[
    (
        "in_keyboard_p99_ms",
        "wm keyboard input-to-photon p99 ms",
        &["input_to_photon", "keyboard", "p99_ns"],
        Unit::Ms,
    ),
    (
        "in_mouse_p99_ms",
        "wm mouse input-to-photon p99 ms",
        &["input_to_photon", "mouse", "p99_ns"],
        Unit::Ms,
    ),
    (
        "in_other_p99_ms",
        "wm other-device input-to-photon p99 ms",
        &["input_to_photon", "other", "p99_ns"],
        Unit::Ms,
    ),
    (
        "frame_p99_ms",
        "wm frame time p99 ms",
        &["frame_pacing", "p99_ns"],
        Unit::Ms,
    ),
    (
        "frame_p999_ms",
        "wm frame time p99.9 ms",
        &["frame_pacing", "p999_ns"],
        Unit::Ms,
    ),
    (
        "missed_vblanks_p1",
        "wm missed vblanks (+1)",
        &["frame_pacing", "missed_vblanks"],
        Unit::CountPlusOne,
    ),
    (
        "judder_p1",
        "wm judder count (+1)",
        &["frame_pacing", "judder"],
        Unit::CountPlusOne,
    ),
    (
        "tti_launcher_ms",
        "wm launcher open median ms",
        &["time_to_interactive", "launcher-open", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tti_files_ms",
        "wm file manager open median ms",
        &["time_to_interactive", "file-manager-open", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tti_portal_ms",
        "wm portal dialog median ms",
        &["time_to_interactive", "portal-dialog", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tti_notification_ms",
        "wm notification median ms",
        &["time_to_interactive", "notification", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tti_workspace_ms",
        "wm workspace switch median ms",
        &["time_to_interactive", "workspace-switch", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tr_greeter_ms",
        "wm greeter ready median ms",
        &["session_transitions", "greeter-ready", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tr_login_ms",
        "wm login to first frame median ms",
        &["session_transitions", "login-first-frame", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tr_resume_ms",
        "wm resume median ms",
        &["session_transitions", "resume", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tr_vt_ms",
        "wm VT switch median ms",
        &["session_transitions", "vt-switch", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tr_hotplug_ms",
        "wm output hotplug median ms",
        &["session_transitions", "output-hotplug", "p50_ns"],
        Unit::Ms,
    ),
    (
        "tr_mode_ms",
        "wm mode change median ms",
        &["session_transitions", "mode-change", "p50_ns"],
        Unit::Ms,
    ),
];

/// Frame pacing of a simulated-display capture: real key, simulated key, label.
const SIMULATED: &[(&str, &str, &str)] = &[
    (
        "frame_p99_ms",
        "sim_frame_p99_ms",
        "wm frame time p99 ms (simulated)",
    ),
    (
        "frame_p999_ms",
        "sim_frame_p999_ms",
        "wm frame time p99.9 ms (simulated)",
    ),
    (
        "missed_vblanks_p1",
        "sim_missed_vblanks_p1",
        "wm missed vblanks (+1, simulated)",
    ),
    (
        "judder_p1",
        "sim_judder_p1",
        "wm judder count (+1, simulated)",
    ),
];

/// The veto metrics these gauges add: process, key, label.
pub fn veto() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    let simulated = SIMULATED.iter().map(|(_, key, label)| ("wm", *key, *label));
    ROWS.iter()
        .map(|(key, label, ..)| ("wm", *key, *label))
        .chain(simulated)
}

/// Add the wm gauges of a capture's `profiler.json` to the `all` row. An unobserved gauge (null,
/// or a span with no sample) adds nothing, so the batch reports it as unmeasured.
pub fn add(rows: &mut Rows, capture: &Path) {
    let text = fs::read_to_string(capture.join("profiler.json")).unwrap_or_default();
    let Ok(json) = Json::parse(&text) else { return };
    let gauges = json.get("gauges");
    let entry = rows.entry(("wm".into(), "all".into())).or_default();
    let simulated = gauges
        .get("simulated_display")
        .get("frames")
        .as_f64()
        .is_some_and(|frames| frames > 0.0);

    for (key, _, path, unit) in ROWS {
        let key = match SIMULATED.iter().find(|(real, ..)| real == key) {
            Some((_, sim, _)) if simulated => sim,
            _ => key,
        };
        let leaf = path.iter().fold(gauges, |json, step| json.get(step));
        let Some(value) = leaf.as_f64() else { continue };
        let value = match unit {
            Unit::Ms => value / 1e6,
            Unit::CountPlusOne => value + 1.0,
        };
        // A span row with no observation reads `n: 0` and nulls: `as_f64` already skipped it.
        if value > 0.0 {
            entry.insert(key, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows_of(json: &str) -> Rows {
        let dir =
            std::env::temp_dir().join(format!("gauges-{}-{}", std::process::id(), json.len()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("profiler.json"), json).unwrap();
        let mut rows = Rows::new();
        add(&mut rows, &dir);
        let _ = fs::remove_dir_all(&dir);
        rows
    }

    #[test]
    fn gauges_become_millisecond_and_count_metrics_of_the_wm_row() {
        let rows = rows_of(
            r#"{"gauges":{"input_to_photon":{"keyboard":{"n":3,"p99_ns":12500000},"mouse":{"n":0,"p99_ns":null}},
            "frame_pacing":{"frames":9,"missed_vblanks":2,"judder":0,"p99_ns":33000000,"p999_ns":34000000},
            "time_to_interactive":{"launcher-open":{"n":1,"p50_ns":80000000}},
            "session_transitions":{"vt-switch":{"n":1,"p50_ns":250000000},"resume":{"n":0,"p50_ns":null}}}}"#,
        );
        let all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(all["in_keyboard_p99_ms"], 12.5);
        assert!(!all.contains_key("in_mouse_p99_ms"));
        assert_eq!(all["frame_p99_ms"], 33.0);
        assert_eq!(all["frame_p999_ms"], 34.0);
        assert_eq!(all["missed_vblanks_p1"], 3.0);
        assert_eq!(all["judder_p1"], 1.0);
        assert_eq!(all["tti_launcher_ms"], 80.0);
        assert_eq!(all["tr_vt_ms"], 250.0);
        assert!(!all.contains_key("tr_resume_ms"));
    }

    #[test]
    fn a_simulated_display_reports_its_pacing_apart() {
        let rows = rows_of(
            r#"{"gauges":{"frame_pacing":{"frames":9,"missed_vblanks":2,"judder":0,"p99_ns":9000000},
            "simulated_display":{"frames":9}}}"#,
        );
        let all = &rows[&("wm".to_owned(), "all".to_owned())];
        assert_eq!(all["sim_frame_p99_ms"], 9.0);
        assert_eq!(all["sim_missed_vblanks_p1"], 3.0);
        assert!(!all.contains_key("frame_p99_ms") && !all.contains_key("missed_vblanks_p1"));
    }

    #[test]
    fn a_capture_without_gauges_adds_nothing() {
        assert!(
            rows_of(r#"{"loop_block_ns":1}"#)
                .get(&("wm".to_owned(), "all".to_owned()))
                .is_none_or(|row| row.is_empty())
        );
    }

    #[test]
    fn every_gauge_is_a_veto_metric() {
        assert_eq!(veto().count(), ROWS.len() + SIMULATED.len());
        assert!(veto().all(|(process, ..)| process == "wm"));
    }
}
