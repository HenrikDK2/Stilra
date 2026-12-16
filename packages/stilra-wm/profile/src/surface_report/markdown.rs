//! report.md surface sections (surface_report.why_not_lazy, upload_rows, markdown).

use super::{Counter, bit_name};
use crate::json::Value;
use crate::py;

struct App {
    name: String,
    surfaces: i64,
    lazy: i64,
    bits: Counter<String>,
    dwell: Vec<(String, f64)>,
}

/// Per app: surfaces blocked by each gate bit, and surfaces whose last mask was 0.
fn why_not_lazy(clients: &[Value]) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();

    for row in clients {
        if row["gate_mask"].is_null() {
            continue;
        }

        let name = if row["app_id"].truthy() {
            py::str_of(&row["app_id"])
        } else {
            "?".to_owned()
        };
        let index = apps
            .iter()
            .position(|app| app.name == name)
            .unwrap_or_else(|| {
                apps.push(App {
                    name,
                    surfaces: 0,
                    lazy: 0,
                    bits: Counter::default(),
                    dwell: Vec::new(),
                });
                apps.len() - 1
            });
        let app = &mut apps[index];
        app.surfaces += 1;
        app.lazy += i64::from(row["gate_mask"].is_number() && row["gate_mask"].f() == 0.0);

        for bit in row["gate_bits"].entries().map(|(bit, _)| bit) {
            app.bits.add(bit.to_string(), 1);
        }

        for (key, value) in row["gate_dwell_ms"].entries() {
            match app.dwell.iter_mut().find(|(name, _)| name == key) {
                Some((_, total)) => *total += value.f(),
                None => app.dwell.push((key.to_string(), value.f())),
            }
        }
    }

    // perf-ok: stable order matters (ties keep input order)
    apps.sort_by_key(|app| -app.surfaces);

    apps
}

fn label(row: &Value) -> String {
    if row["app_id"].truthy() {
        py::str_of(&row["app_id"])
    } else {
        "?".to_owned()
    }
}

fn upload_lines(clients: &[Value], lines: &mut Vec<String>) {
    let mut rows: Vec<&Value> = clients
        .iter()
        .filter(|row| row["upload"]["bytes"].truthy())
        .collect();

    if rows.is_empty() {
        return;
    }

    lines.extend(
        [
            "",
            "## Surface uploads",
            "",
            "| Surface | Uploads | Full | Bytes | Rects | Staging pool hit/miss | \
             Staged / pinned bytes | GPU copy ms |",
            "| --- | ---: | ---: | ---: | ---: | --- | --- | ---: |",
        ]
        .map(str::to_owned),
    );
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|a, b| crate::num::cmp(&b["upload"]["bytes"], &a["upload"]["bytes"]));

    for row in rows.into_iter().take(12) {
        let (counts, upload) = (&row["counts"], &row["upload"]);
        let full = counts["full-upload"].i();
        let total = full + counts["damage-upload"].i();
        let app = label(row).replace('|', "&#124;");
        let get = |key: &str| {
            if upload.has(key) {
                upload[key].clone()
            } else {
                Value::Int(0)
            }
        };

        lines.push(format!(
            "| {app} #{} | {total} | {full} | {} | {} | {}/{} | {} / {} | {:.3} |",
            py::str_of(&row["surface_id"]),
            py::comma(upload["bytes"].i()),
            py::str_of(&get("rects")),
            py::str_of(&get("pool_hits")),
            py::str_of(&get("pool_misses")),
            py::comma(get("staged_bytes").i()),
            py::comma(get("pinned_bytes").i()),
            get("gpu_copy_ns").f() / 1e6,
        ));
    }
}

fn lazy_lines(clients: &[Value], lines: &mut Vec<String>) {
    let apps = why_not_lazy(clients);

    if apps.is_empty() {
        return;
    }

    lines.extend(["", "## Why not lazy", ""].map(str::to_owned));

    for app in apps.iter().take(12) {
        let mut bits = app.bits.entries.clone();
        // perf-ok: stable order matters (ties keep input order)
        bits.sort_by_key(|(_, count)| -count);
        let bits: Vec<String> = bits
            .iter()
            .map(|(bit, count)| format!("{} ×{count}", bit_name(bit)))
            .collect();
        let total: f64 = app.dwell.iter().map(|(_, ms)| ms).sum();
        let mut held = app.dwell.clone();
        // perf-ok: stable order matters (ties keep input order)
        held.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let held: Vec<String> = held
            .iter()
            .take(4)
            .map(|(key, ms)| format!("{key} {:.0}%", 100.0 * ms / total))
            .collect();
        let bits = if bits.is_empty() {
            "never blocked".to_owned()
        } else {
            bits.join(", ")
        };

        let dwell = if total != 0.0 {
            format!(" · dwell {}", held.join(", "))
        } else {
            String::new()
        };
        lines.push(format!(
            "- {} · {}/{} surfaces textured-only now · {bits}{dwell}",
            app.name, app.lazy, app.surfaces
        ));
    }
}

pub fn markdown(data: &Value) -> Vec<String> {
    let clients = data["costly_clients"].items();
    let mut lines = Vec::new();
    upload_lines(clients, &mut lines);
    lazy_lines(clients, &mut lines);
    let viewports: Vec<&Value> = clients
        .iter()
        .filter(|row| row["viewport"].truthy())
        .collect();

    if !viewports.is_empty() {
        lines.extend(["", "## Viewport damage", ""].map(str::to_owned));

        for row in viewports.into_iter().take(12) {
            let view = &row["viewport"];
            let buffer = &row["buffer"];
            let area = crate::num::mul(&or_zero(&buffer["width"]), &or_zero(&buffer["height"]));
            let mapped = crate::num::mul(&view["width"], &view["height"]);

            let ratio = if area.truthy() {
                format!("{:.1}% of buffer", 100.0 * mapped.f() / area.f())
            } else {
                "buffer size unknown".to_owned()
            };
            lines.push(format!(
                "- {} #{} · surface damage {} px → buffer {}×{}+{}+{} ({ratio})",
                label(row),
                py::str_of(&row["surface_id"]),
                py::str_of(&view["surface_pixels"]),
                py::str_of(&view["width"]),
                py::str_of(&view["height"]),
                py::str_of(&view["x"]),
                py::str_of(&view["y"]),
            ));
        }
    }

    let fallbacks: Vec<&Value> = clients
        .iter()
        .filter(|row| row["viewport_fallback"].truthy())
        .collect();

    if !fallbacks.is_empty() {
        lines.extend(
            [
                "",
                "## Viewport damage fallbacks (whole buffer uploaded)",
                "",
            ]
            .map(str::to_owned),
        );

        for row in fallbacks.into_iter().take(12) {
            let why: Vec<String> = row["viewport_fallback"]
                .entries()
                .map(|(why, count)| format!("{why} ×{}", py::str_of(count)))
                .collect();
            lines.push(format!(
                "- {} #{} · {}",
                label(row),
                py::str_of(&row["surface_id"]),
                why.join(", ")
            ));
        }
    }

    let oversized: Vec<&Value> = clients
        .iter()
        .filter(|row| row["oversized"].truthy())
        .collect();

    if !oversized.is_empty() {
        lines.extend(["", "## Oversized surfaces (WM-16)", ""].map(str::to_owned));

        for row in oversized.into_iter().take(12) {
            let size = &row["oversized"];
            lines.push(format!(
                "- {} #{} · {}×{} exceeds the {} px texture edge; not drawn",
                label(row),
                py::str_of(&row["surface_id"]),
                py::str_of(&size["width"]),
                py::str_of(&size["height"]),
                py::str_of(&size["limit"]),
            ));
        }
    }

    lines
}

fn or_zero(value: &Value) -> Value {
    if value.truthy() {
        value.clone()
    } else {
        Value::Int(0)
    }
}
