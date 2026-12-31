//! `gpu sim` rows: exact per-frame GPU work recorded on lavapipe. Every path is simulated;
//! owner hardware has not confirmed any of them. `peak` is the busiest frame.
use super::Costs;
use crate::json::Value;

/// `(path, unit)` of each argument of the three `gpu-sim*` events, in argument order.
const ROWS: [(&str, [(&str, &str); 4]); 3] = [
    (
        "gpu-sim",
        [
            ("gpu.sim.passes", "count"),
            ("gpu.sim.draws", "count"),
            ("gpu.sim.pipeline_binds", "count"),
            ("gpu.sim.barriers", "count"),
        ],
    ),
    (
        "gpu-sim-data",
        [
            ("gpu.sim.upload_bytes", "B"),
            ("gpu.sim.copy_bytes", "B"),
            ("gpu.sim.shm_import_bytes", "B"),
            ("gpu.sim.shaded_px", "px"),
        ],
    ),
    (
        "gpu-sim-cost",
        [
            ("gpu.sim.transitions", "count"),
            ("gpu.sim.descriptor_updates", "count"),
            ("gpu.sim.render_cpu_ns", "ns"),
            ("", ""),
        ],
    ),
];

impl Costs {
    pub(super) fn gpu_sim(&mut self, event: &Value, name: &str) {
        let Some((_, rows)) = ROWS.iter().find(|(event_name, _)| *event_name == name) else {
            return;
        };

        for (index, (path, unit)) in rows.iter().enumerate() {
            if !path.is_empty() {
                let amount = event["args"][format!("arg{index}").as_str()].i();
                self.add(event, "gpu sim", *path, unit, amount);
            }
        }
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn a_frame_adds_every_counter_with_its_busiest_frame() {
    let mut costs = Costs::default();
    for draws in [3, 9] {
        let args = crate::obj! { "arg0" => 1, "arg1" => draws, "arg2" => 2, "arg3" => 4 };
        costs.observe(true, "gpu-sim", &crate::obj! { "args" => args });
    }
    let report = costs.summary();
    let row = report["gpu sim"]
        .items()
        .iter()
        .find(|row| row["path"].s() == "gpu.sim.draws")
        .unwrap();

    assert_eq!(
        (row["count"].i(), row["total"].i(), row["peak"].i()),
        (2, 12, 9)
    );
    assert_eq!(report["gpu sim"].items().len(), 4);
}
