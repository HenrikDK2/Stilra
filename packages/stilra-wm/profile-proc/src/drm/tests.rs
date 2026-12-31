#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn pci_identity_requires_exact_delimiters_and_valid_ranges() {
    for valid in ["0000:00:02.0", "ABCD:EF:1F.7"] {
        assert!(pci_device(valid), "{valid}");
    }
    for invalid in [
        "0000.00:02.0",
        "0000:00.02.0",
        "0000:00:02:0",
        "0000:00:20.0",
        "0000:00:02.8",
        "0000:00:02.0extra",
    ] {
        assert!(!pci_device(invalid), "{invalid}");
    }
}

fn category<'a>(rows: &'a [Value], name: &str) -> &'a Value {
    rows.iter().find(|row| row["category"].s() == name).unwrap()
}

#[test]
fn bytes_and_binary_units_keep_all_memory_categories_distinct() {
    let counters = [
        ("drm-total-vram", "20"),
        ("drm-shared-vram", "2 KiB"),
        ("drm-resident-vram", "3 MiB"),
        ("drm-active-vram", "0"),
        ("drm-purgeable-vram", "4 B"),
    ]
    .into_iter()
    .map(|(key, value)| text_counter(key, value).unwrap())
    .collect::<Vec<_>>();
    let rows = memory_rows(&counters);
    assert_eq!(rows.len(), 5);
    for (name, bytes) in [
        ("total", 20),
        ("shared", 2048),
        ("resident", 3_145_728),
        ("active", 0),
        ("purgeable", 4),
    ] {
        assert_eq!(category(&rows, name)["bytes"], Value::from(bytes));
        assert_eq!(category(&rows, name)["status"].s(), "complete");
    }
    assert!(text_counter("drm-total-cycles-render", "99").is_none());
    assert!(text_counter("drm-total-", "99").is_none());
}

#[test]
fn resident_aliases_dedupe_equal_values_and_reject_conflicts() {
    let equal = [
        text_counter("drm-memory-vram", "1 KiB").unwrap(),
        text_counter("drm-resident-vram", "1024").unwrap(),
    ];
    let rows = memory_rows(&equal);
    assert_eq!(category(&rows, "resident")["bytes"], Value::Int(1024));
    assert_eq!(category(&rows, "resident")["raw"].items().len(), 2);
    assert!(category(&rows, "total")["bytes"].is_null());
    let unequal = [
        text_counter("drm-memory-vram", "2").unwrap(),
        text_counter("drm-resident-vram", "3").unwrap(),
    ];
    let rows = memory_rows(&unequal);
    assert!(category(&rows, "resident")["bytes"].is_null());
    assert_eq!(
        category(&rows, "resident")["reason"].s(),
        "conflicting_counters_or_aliases"
    );
}

#[test]
fn malformed_and_overflowing_counters_retain_raw_text_without_zero() {
    for raw in [
        "",
        "-1",
        "+1",
        "1.5",
        "1 GiB",
        "1 KiB extra",
        "18446744073709551616",
        "18446744073709551615 MiB",
    ] {
        let counter = text_counter("drm-resident-vram", raw).unwrap();
        assert!(counter.bytes.is_none(), "{raw}");
        assert_eq!(counter.raw.s(), raw);
        let rows = memory_rows(&[counter]);
        assert!(category(&rows, "resident")["bytes"].is_null());
        assert_eq!(category(&rows, "resident")["status"].s(), "unavailable");
    }
    assert_eq!(
        text_counter("drm-total-vram", "18446744073709551615")
            .unwrap()
            .bytes,
        Some(u64::MAX)
    );
}
