//! What the other benchmark drivers (`bench-compare`) take from the stage-2 runtime.

use super::suite::{AREAS, area_name};
use crate::common::Result;

pub use super::build::{Snapshot, build_snapshot, git_revision, phase};
pub use super::lines::Lines;
pub use super::measure::Plan;
pub use super::report::make_stage2_report;
pub use super::report::{affinity, hostname_hash, obj, pretty, sha256, stats, text};
pub use super::resources::{Edge, Window, counters, cpu_time, fields};
pub use super::runner::{REPEATS, SAMPLES, capture_rows, renderer_list, tempdir};
pub use super::suite::{MINIMAL_SAMPLES, area_accepts_selection, scenario_names};
pub use super::suite::{NARROW, OUTPUT_SIZES, WIDE};

/// An `--area` value with aliases resolved, or the usage error `bench` prints.
pub fn checked_area(name: &str) -> Result<String> {
    let name = area_name(name);

    if !AREAS.contains(&name) {
        return Err(format!(
            "error: invalid --area {name:?}; choose from {}",
            AREAS.join(", ")
        ));
    }

    Ok(name.to_owned())
}
