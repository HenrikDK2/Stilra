//! Checks the documented thresholds and rule classes in
//! docs/architecture/profiler-diagnosis.md against the profiler constants.
//!
//! The Rust port keeps the thresholds as `f64` constants; the key names and the Python number
//! type (an integer prints as `20`, a float as `2.0`) come from the Python `THRESHOLDS` tables.

use super::rust_text::is_word;
use super::{read_lossy, root, verdict};
use crate::episodes::classify as episode;
use crate::json::repr_f64;
use crate::rule_text as rule;

const DIAGNOSIS: &str = "docs/architecture/profiler-diagnosis.md";

/// Whether the Python table held the threshold as an `int`.
const INT: bool = true;
const FLOAT: bool = false;

/// `rule_text.THRESHOLDS` then `episodes.THRESHOLDS`: `(key, value, int)`.
const THRESHOLDS: &[(&str, f64, bool)] = &[
    ("commit_min_count", rule::COMMIT_MIN_COUNT, INT),
    ("commit_mean_ns", rule::COMMIT_MEAN_NS, INT),
    (
        "commit_min_core_percent",
        rule::COMMIT_MIN_CORE_PERCENT,
        FLOAT,
    ),
    ("full_damage_share", rule::FULL_DAMAGE_SHARE, FLOAT),
    ("full_damage_min_px", rule::FULL_DAMAGE_MIN_PX, INT),
    ("upload_full_share", rule::UPLOAD_FULL_SHARE, FLOAT),
    ("overdraw_ratio", rule::OVERDRAW_RATIO, FLOAT),
    ("no_change_frame_share", rule::NO_CHANGE_FRAME_SHARE, FLOAT),
    ("no_change_min_frames", rule::NO_CHANGE_MIN_FRAMES, INT),
    ("callback_over_refresh", rule::CALLBACK_OVER_REFRESH, FLOAT),
    ("storm_over_refresh", rule::STORM_OVER_REFRESH, FLOAT),
    ("storm_total_per_s", rule::STORM_TOTAL_PER_S, INT),
    (
        "compose_min_core_percent",
        rule::COMPOSE_MIN_CORE_PERCENT,
        FLOAT,
    ),
    ("idle_handlers_per_s", rule::IDLE_HANDLERS_PER_S, FLOAT),
    (
        "idle_process_wakeups_per_s",
        rule::IDLE_PROCESS_WAKEUPS_PER_S,
        FLOAT,
    ),
    ("duplicate_min_mib", rule::DUPLICATE_MIN_MIB, FLOAT),
    (
        "process_cpu_core_percent",
        rule::PROCESS_CPU_CORE_PERCENT,
        FLOAT,
    ),
    ("growth_min_mib", rule::GROWTH_MIN_MIB, FLOAT),
    ("growth_min_percent", rule::GROWTH_MIN_PERCENT, FLOAT),
    ("growth_min_seconds", rule::GROWTH_MIN_SECONDS, FLOAT),
    ("collector_cpu_percent", rule::COLLECTOR_CPU_PERCENT, FLOAT),
    ("events_per_s", rule::EVENTS_PER_S, INT),
    ("typing_keys_per_s", episode::TYPING_KEYS_PER_S, INT),
    ("pointer_motion_per_s", episode::POINTER_MOTION_PER_S, INT),
    ("cadence_min_hz", episode::CADENCE_MIN_HZ, INT),
    ("cadence_max_cv", episode::CADENCE_MAX_CV, FLOAT),
    ("idle_commits_per_s", episode::IDLE_COMMITS_PER_S, INT),
    ("idle_frames_per_s", episode::IDLE_FRAMES_PER_S, INT),
];

/// `re.search(rf"`{key}`[^\n]*\b{re.escape(value)}\b", doc)`.
fn documents(doc: &str, key: &str, value: &str) -> bool {
    let needle = format!("`{key}`");

    doc.match_indices(&needle).any(|(at, _)| {
        let line = doc[at + needle.len()..].split('\n').next().unwrap_or("");

        line.match_indices(value).any(|(position, _)| {
            let before = line[..position].chars().next_back().unwrap_or('`');
            let after = line[position + value.len()..].chars().next();

            !is_word(before) && !after.is_some_and(is_word)
        })
    })
}

#[test]
fn documented_thresholds() {
    let doc = read_lossy(&root().join(DIAGNOSIS));
    let mut errors = Vec::new();

    for (key, value, integer) in THRESHOLDS {
        if *integer && value.fract() != 0.0 {
            errors.push(format!(
                "`{key}` = {value} is no longer an integer threshold"
            ));
            continue;
        }

        let text = if *integer {
            format!("{value:.0}")
        } else {
            repr_f64(*value)
        };

        if !documents(&doc, key, &text) {
            errors.push(format!(
                "profiler-diagnosis.md does not document `{key}` = {text}"
            ));
        }
    }

    for (name, _, _) in rule::RULES {
        if !doc.contains(&format!("`{name}`")) {
            errors.push(format!(
                "profiler-diagnosis.md does not describe rule `{name}`"
            ));
        }
    }

    verdict("documented thresholds", &errors);
}
