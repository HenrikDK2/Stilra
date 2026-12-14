//! report.md memory sections (memory.py `line`, `markdown`).

use crate::json::Value;
use crate::py::str_of;
use crate::{memory_components, memory_diagnostics, memory_tree};

const MIB: f64 = 1_048_576.0;

fn line(row: &Value) -> String {
    let description: Vec<String> = [&row["source"], &row["detail"]]
        .iter()
        .filter(|value| value.truthy())
        .map(|value| str_of(value))
        .collect();
    let pools = if row["pools"].truthy() {
        format!(
            " · {} mapped pools ({:.2} MiB mapped)",
            str_of(&row["pools"]),
            row["peak_mapped_kib"].f() / 1024.0
        )
    } else {
        String::new()
    };

    format!(
        "{}{pools} · {:.2} MiB peak · {:+.2} MiB",
        description.join(" · "),
        row["peak"].f() / MIB,
        row["growth"].f() / MIB
    )
}

fn owner_line(row: &Value) -> String {
    format!(
        "- {} ({}) · {}",
        str_of(&row["name"]),
        str_of(&row["pid"]),
        line(row)
    )
}

fn descending(left: f64, right: f64) -> std::cmp::Ordering {
    (-left)
        .partial_cmp(&-right)
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn process_lines(data: &Value, components: &[&Value], lines: &mut Vec<String>) {
    let mut largest: Vec<(&Value, &Value)> = data["processes"]
        .items()
        .iter()
        .flat_map(|component| {
            component["sources"]
                .items()
                .iter()
                .map(move |row| (component, row))
        })
        .collect();
    largest.sort_by(|left, right| descending(left.1["peak"].f(), right.1["peak"].f()));
    lines.extend(["".into(), "Largest resident sources by process".into()]);
    lines.extend(largest.iter().take(10).map(|(component, row)| {
        format!(
            "- {} ({}) · {}",
            str_of(&component["name"]),
            str_of(&component["pid"]),
            line(row)
        )
    }));

    if components.is_empty() {
        return;
    }

    lines.extend(["".into(), "Latest process rollup (MiB)".into()]);

    for component in components.iter().take(10) {
        let values: Vec<String> = component["rollup"]
            .entries()
            .filter(|(_, size)| !size.is_null())
            .map(|(key, size)| format!("{key} {:.2}", size.f() / 1024.0))
            .collect();

        if !values.is_empty() {
            lines.push(format!(
                "- {} ({}) · {}",
                str_of(&component["name"]),
                str_of(&component["pid"]),
                values.join(" · ")
            ));
        }
    }
}

fn top_sources(data: &Value, components: &[&Value], lines: &mut Vec<String>) {
    if components.is_empty() {
        return;
    }

    lines.extend(["".into(), "Top sources by process".into()]);

    for component in components {
        let pid = &component["pid"];
        let resident: Vec<String> = component["sources"]
            .items()
            .iter()
            .take(3)
            .map(line)
            .collect();
        lines.push(format!(
            "- {} ({}) · PSS · {}",
            str_of(&component["name"]),
            str_of(pid),
            resident.join(" • ")
        ));
        let retained: Vec<String> = data["owners"]
            .items()
            .iter()
            .filter(|row| row["pid"] == *pid)
            .take(3)
            .map(line)
            .collect();

        if !retained.is_empty() {
            lines.push(format!(
                "  - Tracked allocations · {}",
                retained.join(" • ")
            ));
        }
    }
}

/// report.md memory tree, component heaps and "Memory".
pub fn markdown(data: &Value) -> Vec<String> {
    let mut lines = memory_tree::markdown(&data["idle_budget"]);
    lines.extend(memory_components::markdown(&data["component_heaps"]));
    lines.extend([
        "".into(),
        "## Memory".into(),
        "".into(),
        "Peak PSS and change from first to last observation.".into(),
    ]);

    if data["overall"].truthy() {
        lines.extend(
            data["overall"]
                .items()
                .iter()
                .map(|row| format!("- {}", line(row))),
        );
    } else {
        lines.push("- Mapping attribution unavailable for this capture.".into());
    }

    let mut components: Vec<&Value> = data["processes"].items().iter().collect();
    components
        .sort_by(|left, right| descending(left["latest_pss_kib"].f(), right["latest_pss_kib"].f()));
    process_lines(data, &components, &mut lines);

    if data["owners"].truthy() {
        lines.extend([
            "".into(),
            "Tracked allocations (may overlap PSS and DRM totals)".into(),
        ]);
        lines.extend(data["owners"].items().iter().take(12).map(owner_line));
    }

    if data["drm"].truthy() {
        lines.extend([
            "".into(),
            "DRM client memory by region (resident when available)".into(),
        ]);
        lines.extend(data["drm"].items().iter().take(8).map(owner_line));
    }

    top_sources(data, &components, &mut lines);

    for (heading, prefix) in [
        ("Profiler ring storage", "Profiler"),
        ("Vulkan heap estimates", "Vulkan"),
    ] {
        let rows: Vec<&Value> = data["diagnostics"]
            .items()
            .iter()
            .filter(|row| row["source"].s().starts_with(prefix))
            .collect();

        if !rows.is_empty() {
            lines.extend(["".into(), heading.into()]);
            lines.extend(rows.into_iter().map(owner_line));
        }
    }

    lines.extend(memory_diagnostics::markdown(&data["phase_diagnostics"]));
    lines
}
