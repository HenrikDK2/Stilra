use super::{integer, label, number, retained};
use crate::json::Value;

fn owner(row: &Value) -> String {
    format!(
        "{} · {} {} · {} · {}×{} · generation {}",
        label(&row["name"]),
        label(&row["owner_kind"]),
        integer(&row["owner_id"]),
        label(&row["basis"]),
        integer(&row["width"]),
        integer(&row["height"]),
        integer(&row["map_generation"])
    )
}

pub(super) fn owners(rows: &[Value], lines: &mut Vec<String>) {
    lines.extend(["".into(), "### Retained owners".into(), "".into(),
        "Each row keeps its own allocation basis. Categories overlap and are never summed; GPU or driver bytes are never subtracted from RSS. Changed or unknown surface generations are not compared. Missing driver estimates stay unknown.".into()]);
    for phase in rows {
        let data = &phase["owners"];
        lines.push(format!(
            "- **{}**: owner before {} / after {}; {} comparable rows, {} unavailable deltas.",
            label(&phase["name"]),
            label(&data["before"]["status"]),
            label(&data["after"]["status"]),
            integer(&data["compared_rows"]),
            integer(&data["unavailable_deltas"])
        ));
        for endpoint in ["before", "after"] {
            if data[endpoint]["reason"].truthy() {
                lines.push(format!(
                    "  - {endpoint}: {}.",
                    label(&data[endpoint]["reason"])
                ));
            }
        }
        for row in data["largest_positive_changes"].items().iter().take(3) {
            lines.push(format!(
                "  - Retained increase: {} · {} → {} MiB ({} MiB).",
                owner(row),
                number(&row["begin_bytes"], 1_048_576.0, false),
                number(&row["end_bytes"], 1_048_576.0, false),
                number(&row["delta_bytes"], 1_048_576.0, true)
            ));
        }
        let groups = &data["current_surface_groups"];
        if groups["status"].s() == "complete" && groups["rows"].items().is_empty() {
            lines.push("  - No surface gauges observed at the endpoint.".into());
        }
        for row in groups["rows"].items().iter().take(3) {
            lines.push(format!(
                "  - Current surface group · {} · {} · {} · {} surfaces ({}) · {} MiB observed.",
                label(&row["name"]),
                label(&row["basis"]),
                label(&row["state"]),
                integer(&row["surfaces"]),
                label(&groups["status"]),
                number(&row["bytes"], 1_048_576.0, false)
            ));
        }
        for row in data["largest_current_surfaces"].items().iter().take(3) {
            lines.push(format!(
                "  - Current surface observation: {} · {} MiB.",
                owner(row),
                number(&row["bytes"], 1_048_576.0, false)
            ));
        }
        if data["status"].s() == "observed" {
            lines.push(format!("  - Allocator in use: {} MiB; trace allocated capacity: {} MiB; resource sampler occupied: {} MiB.",
                retained(&data["scalars"]["allocator"]["in_use_bytes"], 1_048_576.0),
                retained(&data["scalars"]["profiler"]["trace_allocated_bytes"], 1_048_576.0),
                retained(&data["scalars"]["profiler"]["resource_sampler_occupied_bytes"], 1_048_576.0)));
        }
    }
    lines.push("Surface groups count observed gauges by category, basis and lazy state. Counts overlap across gauges. Lazy means texture-only storage. Visibility and physical VRAM remain unknown. This report shows the first three of each; the JSON lists every group, increase and surface row. Absence becomes zero only for complete matching checkpoints and supported bases.".into());
}

pub(super) fn snapshot(data: &Value, lines: &mut Vec<String>) {
    lines.extend([
        "".into(),
        "### Snapshot observation windows".into(),
        "".into(),
    ]);
    if data["status"].s() == "unavailable" {
        lines.push(format!("Unavailable: {}.", label(&data["reason"])));
        return;
    }

    lines.push(format!("Pairing: {}. Sections are observed at different times during the dump; the pre-copy to late difference is not a transient peak.", label(&data["identity_status"])));
    lines.extend([
        "".into(),
        "| Observation | Start monotonic ns | End monotonic ns |".into(),
        "| --- | ---: | ---: |".into(),
    ]);
    for (name, window) in data["windows"].entries() {
        lines.push(format!(
            "| {name} | {} | {} |",
            integer(&window["start_ns"]),
            integer(&window["end_ns"])
        ));
    }
    let values = &data["measurements"];
    lines.extend(["".into(), format!("- Snapshot PSS, pre-copy → late (Δ): {} MiB.", retained(&values["heap"]["pss_kib"], 1024.0)),
        format!("- Allocator in use, pre-copy → late (Δ): {} MiB.", retained(&values["allocator"]["in_use_bytes"], 1_048_576.0)),
        "Legacy values without identity and observation windows remain unpaired; their differences are unavailable.".into()]);
}
