//! Seams to the desktop-rows, cost-ranking and wm-bench driver ports.

use crate::common::Result;
use crate::common::json::Json;
use crate::{driver, report};
use std::path::Path;

/// Rows of the desktop operations report for the snapshot's wm-bench.
pub fn desktop_rows(exe: &Path, quick: bool, only: &[String]) -> Result<Vec<Json>> {
    report::desktop_rows(exe, quick, only)
}

/// Cost ranking markdown for the machine-readable results.
pub fn write_cost_ranking(
    machine_json: &Path,
    output: &Path,
    label: &str,
    competitors: bool,
) -> Result<()> {
    report::write_cost_ranking(machine_json, output, label, competitors)
}

/// One driver run; the result is also stored at `output`.
pub fn run_driver(
    exe: &Path,
    size: &str,
    args: &[String],
    output: &Path,
    stock: bool,
) -> Result<Json> {
    driver::run_driver(exe, size, args, output, stock)
}
