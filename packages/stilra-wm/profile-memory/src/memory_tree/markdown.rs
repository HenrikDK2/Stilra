//! report.md "Idle budget: memory".

use super::{by_descending, kib, mib, or_default, pixels};
use crate::json::Value;
use crate::num;
use crate::py::str_of;

/// Call sites shown here; report.json keeps every site.
const SITES_SHOWN: usize = 20;

fn heading(data: &Value, lines: &mut Vec<String>) {
    let total = &data["wm_pss_kib"];
    lines.extend([
        String::new(),
        "## Idle budget: memory".into(),
        String::new(),
        format!(
            "wm PSS {} · anon {}. Tree: kernel mapping class → allocator → gauges → heap \
             subsystem → call site.",
            mib(total),
            mib(&data["wm_pss_anon_kib"])
        ),
    ]);

    for (name, entry) in data["groups"].entries() {
        let share = if total.truthy() {
            100.0 * entry["pss_kib"].f() / total.f()
        } else {
            0.0
        };
        lines.push(format!(
            "- {name} · {} PSS ({share:.0}%)",
            mib(&entry["pss_kib"])
        ));

        for child in entry["children"].items().iter().take(6) {
            if num::ge(&child["pss_kib"], &Value::Int(256)) {
                lines.push(format!(
                    "  - {} · {} · {} maps",
                    str_of(&child["class"]),
                    mib(&child["pss_kib"]),
                    str_of(&child["mappings"])
                ));
            }
        }
    }

    let fraction = &data["unclassified_fraction"];
    let limit = data["unclassified_limit"].f();

    let verdict = if !fraction.is_null() && fraction.f() < limit {
        "ok"
    } else {
        "OVER"
    };
    lines.extend([
        String::new(),
        format!(
            "Unclassified: {} ({:.1}% of wm PSS, limit {:.0}%) · {verdict}",
            mib(&data["unclassified_kib"]),
            100.0 * fraction.f(),
            100.0 * limit
        ),
        format!(
            "- Large malloc chunks (mmap): {}",
            mib(&data["malloc_large_chunks_kib"])
        ),
    ]);

    for row in data["top_plain_anon"].items().iter().take(5) {
        if num::ge(&row["pss_kib"], &Value::Int(1024)) {
            lines.push(format!(
                "- Unattributed anonymous mapping at {} · {} PSS ({} KiB mapped)",
                str_of(&row["start"]),
                mib(&row["pss_kib"]),
                str_of(&row["size_kib"])
            ));
        }
    }
}

fn allocator_lines(data: &Value, lines: &mut Vec<String>) {
    let allocator = &data["allocator"];

    if !allocator["system_bytes"].is_null() {
        lines.extend([
            String::new(),
            "Retained vs live (glibc, all arenas)".into(),
            format!(
                "- Live (malloc in use + mmapped chunks): {}",
                mib(&allocator["live_kib"])
            ),
            format!(
                "- Held, not live (free lists, arena slack): {} · releasable by malloc_trim \
                 at top of heap {}",
                mib(&allocator["retained_kib"]),
                mib(&kib(&or_default(allocator, "releasable_bytes")))
            ),
        ]);
    }

    if data["gauges"].truthy() {
        lines.extend([
            String::new(),
            "Gauges (may overlap the classes above)".into(),
        ]);
        let mut gauges: Vec<&Value> = data["gauges"].items().iter().collect();
        // perf-ok: stable order matters (ties keep input order)
        gauges.sort_by(|left, right| by_descending(left, right, "bytes"));

        for row in gauges.iter().take(12) {
            let name = row["name"].s();

            let surface = if row["surface_id"].truthy() {
                format!(" · surface #{}", str_of(&row["surface_id"]))
            } else {
                String::new()
            };
            lines.push(format!(
                "- {} · {}{surface}",
                name.strip_prefix("memory:").unwrap_or(name),
                mib(&kib(&row["bytes"]))
            ));
        }
    }
}

fn heap_lines(data: &Value, lines: &mut Vec<String>) {
    let heap = &data["heap"];
    lines.extend([
        String::new(),
        "Heap by subsystem and call site (sampled)".into(),
    ]);

    if let Some(reason) = super::missing_samples(heap) {
        lines.push(format!("- {reason}"));
        return;
    }

    let ratio = &data["heap_sampled_fraction"];
    let estimate = if ratio.is_null() {
        "unknown".into()
    } else {
        format!("{:.0}%", 100. * ratio.f())
    };
    lines.push(format!(
        "- Sampler ran {} s at mean {} KiB · {} live samples · estimated bytes / allocator live bytes {estimate} · {} dropped. Earlier allocations can be absent.",
        str_of(&heap["running_s"]), str_of(&kib(&heap["mean_bytes"])),
        str_of(&heap["live_samples"]), str_of(&heap["dropped"])
    ));
    let mut subsystems: Vec<(&crate::json::Key, &Value)> = heap["by_subsystem"].entries().collect();
    // perf-ok: stable order matters (ties keep input order)
    subsystems.sort_by(|left, right| {
        (-left.1.f())
            .partial_cmp(&-right.1.f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    lines.extend(
        subsystems
            .iter()
            .map(|(name, size)| format!("- {name} · {}", mib(&kib(size)))),
    );
    lines.extend([String::new(), "Top call sites by live bytes".into()]);

    for row in heap["top"].items().iter().take(SITES_SHOWN) {
        let status = if row["unresolved"].truthy() {
            "unresolved · "
        } else {
            ""
        };
        lines.push(format!(
            "- {status}{} live · {} in last 60 s · {} · {} · {}",
            mib(&kib(&row["live_bytes"])),
            mib(&kib(&row["recent_bytes"])),
            str_of(&row["function"]),
            str_of(&row["location"]),
            str_of(&row["subsystem"])
        ));

        if let Some(frames) = row["chains"]
            .items()
            .first()
            .filter(|frames| frames.truthy())
        {
            let frames: Vec<String> = frames.items().iter().map(str_of).collect();
            lines.push(format!("  - via {}", frames.join(" ← ")));
        }
    }
    let total = heap["top"].items().len();

    if total > SITES_SHOWN {
        lines.push(format!(
            "- {} more call sites in report.json",
            total - SITES_SHOWN
        ));
    }
}

/// report.md "Idle budget: memory".
pub fn markdown(data: &Value) -> Vec<String> {
    if !data.truthy() {
        return Vec::new();
    }

    let mut lines = Vec::new();
    heading(data, &mut lines);
    allocator_lines(data, &mut lines);
    lines.extend(pixels::markdown(&data["pixels"]));
    heap_lines(data, &mut lines);

    lines
}
