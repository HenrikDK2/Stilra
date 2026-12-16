//! Render DRM categories and coverage without formatting unknown counters as zero.

use crate::json::Value;

fn amount(value: &Value, signed: bool) -> String {
    if value.is_null() {
        "unknown".into()
    } else if signed {
        format!("{:+.2} MiB", value.f() / 1_048_576.0)
    } else {
        format!("{:.2} MiB", value.f() / 1_048_576.0)
    }
}

pub fn markdown(data: &Value) -> Vec<String> {
    if !data["drm"].truthy() && !data["drm_coverage"].truthy() {
        return Vec::new();
    }

    let mut lines = vec![
        "".into(), "DRM client memory by category and region".into(),
        "Categories and client references may overlap; these observations do not establish unique physical ownership. Missing counters remain unknown.".into(),
    ];

    for row in data["drm"].items().iter().take(12) {
        let identity = if row["identity_scope"].s() == "process_aggregate" {
            "process aggregate; device/client unavailable".to_string()
        } else {
            format!(
                "device {} · client {}",
                row["device"].as_str().unwrap_or("unknown"),
                row["client_id"].as_str().unwrap_or("unknown")
            )
        };
        lines.push(format!(
            "- {} ({}, start {}) · {identity} · {} {} · {} observed peak · {} change · {}",
            row["name"].s(),
            crate::py::str_of(&row["pid"]),
            crate::py::str_of(&row["started"]),
            row["category"].s(),
            row["region"].s(),
            amount(&row["peak"], false),
            amount(&row["growth"], true),
            row["status"].s(),
        ));
    }

    for row in data["drm_coverage"].items().iter().take(8) {
        let reasons = row["latest"]["reasons"]
            .items()
            .iter()
            .map(Value::s)
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!(
            "- {} ({}) fdinfo coverage: {} · {}",
            row["name"].s(),
            crate::py::str_of(&row["pid"]),
            row["latest"]["status"].s(),
            reasons
        ));
    }

    lines
}
