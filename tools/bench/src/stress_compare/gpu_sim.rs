//! Simulated GPU work rates (`work_costs["gpu sim"]` of `report.json`) per wm wall second.
//! Lavapipe counts are exact but simulated: not owner-hardware evidence.

use crate::common::json::Json;

/// `(row path, label)`; the path is also the stress metric name, valued per wm second.
pub const METRICS: &[(&str, &str)] = &[
    ("gpu.sim.passes", "gpu.sim.passes/s (simulated)"),
    ("gpu.sim.draws", "gpu.sim.draws/s (simulated)"),
    (
        "gpu.sim.pipeline_binds",
        "gpu.sim.pipeline_binds/s (simulated)",
    ),
    ("gpu.sim.barriers", "gpu.sim.barriers/s (simulated)"),
    ("gpu.sim.transitions", "gpu.sim.transitions/s (simulated)"),
    (
        "gpu.sim.descriptor_updates",
        "gpu.sim.descriptor_updates/s (simulated)",
    ),
    ("gpu.sim.upload_bytes", "gpu.sim.upload_bytes/s (simulated)"),
    ("gpu.sim.copy_bytes", "gpu.sim.copy_bytes/s (simulated)"),
    (
        "gpu.sim.shm_import_bytes",
        "gpu.sim.shm_import_bytes/s (simulated)",
    ),
    ("gpu.sim.shaded_px", "gpu.sim.shaded_px/s (simulated)"),
    (
        "gpu.sim.render_cpu_ns",
        "gpu.sim.render_cpu_ns/s (simulated)",
    ),
];

/// Per-second rate of every counter in `costs`, over `wall_s` seconds of wm time.
pub fn rates(costs: &Json, wall_s: f64) -> Vec<(&'static str, f64)> {
    if wall_s <= 0.0 {
        return Vec::new();
    }
    let rows = costs.get("work_costs").get("gpu sim").items();

    METRICS
        .iter()
        .filter_map(|(path, _)| {
            let row = rows
                .iter()
                .find(|row| row.get("path").as_str() == Some(path))?;
            Some((*path, row.get("total").as_f64()? / wall_s))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_become_per_second_rates_and_absent_counters_stay_absent() {
        let report = Json::parse(
            r#"{"work_costs":{"gpu sim":[
                {"path":"gpu.sim.draws","unit":"count","count":4,"total":600,"peak":200},
                {"path":"gpu.sim.shaded_px","unit":"px","count":4,"total":4000,"peak":2000}]}}"#,
        )
        .unwrap();

        let found = rates(&report, 2.0);

        assert_eq!(
            found,
            [("gpu.sim.draws", 300.0), ("gpu.sim.shaded_px", 2000.0)]
        );
        assert!(rates(&report, 0.0).is_empty());
    }
}
