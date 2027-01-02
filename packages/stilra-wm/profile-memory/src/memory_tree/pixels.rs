//! Reconcile the wm's `stilra:pixels` gauges with the kernel's `named:pixels` mapping class
//!.
//!
//! Every `PixelStorage` (`stilra_sys::memory::PixelMemory`) is an anonymous mapping named
//! `stilra:pixels`; the gauges below are the ones `packages/stilra-wm/profile-glue/src/memory.rs` emits for
//! such storage (mapped length). A gap beyond `LIMIT` means a holder has no gauge yet, or mapped
//! pages were never touched.

use crate::json::{Dict, Value};
use crate::{num, obj};

const GAUGES: [&str; 9] = [
    "memory:Surface HDR native image",
    "memory:Surface pixel copy",
    "memory:Surface DMA-BUF fallback image",
    "memory:Surface parked unscaled pixels",
    "memory:Surface CPU reader copy",
    "memory:SHM row-diff scratch",
    "memory:Software canvas",
    "memory:HDR output buffer",
    "memory:Pinned pixels awaiting the GPU",
];
const LIMIT: f64 = 0.05;

/// Tracked vs kernel bytes for `named:pixels`, or `None` without kernel classes.
pub fn reconcile(snapshot: &Value) -> Value {
    let captured = snapshot["page_size"]
        .as_i64()
        .filter(|n| *n > 0 && (*n as u64).is_power_of_two());
    let page = captured.unwrap_or_else(|| stilra_sys::memory::page_size() as i64);
    let kernel = &snapshot["kernel"];

    if !kernel["classes"].truthy() {
        return Value::Null;
    }

    let row = kernel["classes"]
        .items()
        .iter()
        .find(|row| row["class"].s() == "named:pixels");
    let mut rows = Dict::new();

    for gauge in snapshot["categories"].items() {
        if GAUGES.contains(&gauge["name"].s()) && gauge["bytes"].truthy() {
            let entry = rows.entry(
                gauge["name"].s(),
                || obj! { "bytes" => 0, "count" => 0, "pages" => 0 },
            );
            let bytes = num::add(&entry["bytes"], &gauge["bytes"]);
            let count = num::add(&entry["count"], &Value::Int(1));
            // Whole pages, rounded up.
            let rounded = num::sub(
                &Value::Int(0),
                &num::floordiv(
                    &num::sub(&Value::Int(0), &gauge["bytes"]),
                    &Value::Int(page),
                ),
            );
            let pages = num::add(&entry["pages"], &rounded);
            entry.set("bytes", bytes);
            entry.set("count", count);
            entry.set("pages", pages);
        }
    }

    // Each gauge is one mapping of whole pages: count it as the kernel does.
    let tracked = num::floordiv(
        &num::mul(
            &crate::resources::py_sum(rows.values().map(|entry| &entry["pages"])),
            &Value::Int(page),
        ),
        &Value::Int(1024),
    );
    let field = |key: &str| row.map_or(Value::Int(0), |row| row[key].clone());
    let pss = field("pss_kib");

    let gap = if pss.truthy() {
        num::div(&num::sub(&tracked, &pss), &pss)
    } else if tracked.truthy() {
        Value::Null
    } else {
        Value::Float(0.0)
    };
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|left, right| {
        (-left.1["bytes"].f())
            .partial_cmp(&-right.1["bytes"].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    obj! {
        "kernel_pss_kib" => pss,
        "kernel_size_kib" => field("size_kib"),
        "mappings" => field("mappings"),
        "tracked_kib" => tracked,"page_size"=>page,"page_size_source"=>if captured.is_some(){"capture"}else{"analysis_host_estimate"},
        "gap_fraction" => gap.clone(),
        "limit" => LIMIT,
        "within_limit" => !gap.is_null() && gap.f().abs() <= LIMIT,
        "gauges" => rows,
    }
}

/// report.md `stilra:pixels` line and gauge holders.
pub fn markdown(ledger: &Value) -> Vec<String> {
    if !ledger.truthy() {
        return Vec::new();
    }

    let gap = &ledger["gap_fraction"];

    let verdict = if ledger["within_limit"].truthy() {
        "ok"
    } else {
        "GAP"
    };

    let gap_text = if gap.is_null() {
        "untracked".to_owned()
    } else {
        format!("{:+.1}%", 100.0 * gap.f())
    };
    let mut lines = vec![
        String::new(),
        format!(
            "stilra:pixels: kernel PSS {:.1} MiB ({} maps, {:.1} MiB mapped) · gauges {:.1} MiB \
             · {gap_text} (limit ±{:.0}%) · {verdict}",
            ledger["kernel_pss_kib"].f() / 1024.0,
            crate::py::str_of(&ledger["mappings"]),
            ledger["kernel_size_kib"].f() / 1024.0,
            ledger["tracked_kib"].f() / 1024.0,
            100.0 * ledger["limit"].f(),
        ),
    ];

    for (name, entry) in ledger["gauges"].entries() {
        lines.push(format!(
            "- {} · {:.1} MiB · {} holders",
            name.strip_prefix("memory:").unwrap_or(name),
            entry["bytes"].f() / (1024.0 * 1024.0),
            crate::py::str_of(&entry["count"])
        ));
    }

    lines
}

#[test]
fn page_rounding_uses_capture() {
    let ledger = reconcile(
        &obj! {"page_size"=>16384,"kernel"=>obj!{"classes"=>crate::list![obj!{"class"=>"named:pixels","pss_kib"=>8}]},"categories"=>crate::list![obj!{"name"=>GAUGES[0],"bytes"=>4097}]},
    );
    assert_eq!(ledger["tracked_kib"].i(), 16);
    assert_eq!(ledger["kernel_pss_kib"].i(), 8);
}
