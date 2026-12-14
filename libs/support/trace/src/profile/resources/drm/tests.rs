//! Recorded-style fdinfo fixtures exercise categories, identities and missing evidence.
mod bounds;
mod export;

use super::{
    CLIENT_LIMIT, CLIENTS, CONFLICT, Collector, IDENTITY_ERROR, INVALID_VALUE, Inventory, OVERFLOW,
    Sample,
};

fn collector() -> Collector {
    Collector::new(
        1,
        &Inventory {
            len: 1,
            observed_ns: 1,
            ..Inventory::default()
        },
    )
}

fn fdinfo(driver: &str, device: Option<&str>, client: u64, counters: &str) -> Vec<u8> {
    let device = device.map_or(String::new(), |device| format!("drm-pdev:\t{device}\n"));
    format!("pos:\t0\nflags:\t02000002\ndrm-driver:\t{driver}\n{device}drm-client-id:\t{client}\n{counters}").into_bytes()
}

fn collected(counters: &str) -> Sample {
    let mut collector = collector();
    collector.push(&fdinfo("i915", Some("0000:00:02.0"), 7, counters));
    collector.sample
}

fn value(sample: &Sample, name: &[u8], category: usize) -> Option<u64> {
    let region = sample
        .regions
        .iter()
        .find(|region| region.name.as_bytes() == name)?;
    (region.present & !region.invalid & (1 << category) != 0).then_some(region.values[category])
}

fn encoded(sample: &Sample) -> String {
    let mut bytes = vec![b'{'];
    super::write(&mut bytes, sample).unwrap();
    bytes.push(b'}');
    String::from_utf8(bytes).unwrap()
}

#[test]
fn all_standard_memory_categories_keep_their_own_values_and_units() {
    let sample = collected(concat!(
        "drm-total-memory:\t32 MiB\n",
        "drm-shared-memory:\t4096 KiB\n",
        "drm-resident-memory:\t16777216\n",
        "drm-active-memory:\t8388608 B\n",
        "drm-purgeable-memory:\t2 MiB \t\n",
        "drm-engine-render:\t4500000 ns\n",
        "drm-engine-capacity-render:\t2\n",
        "drm-total-cycles-render:\t500000\n",
    ));
    assert_eq!(sample.flags, 0);

    for (index, expected) in [32 << 20, 4 << 20, 16 << 20, 8 << 20, 2 << 20]
        .iter()
        .enumerate()
    {
        assert_eq!(value(&sample, b"memory", index), Some(*expected));
    }

    assert_eq!(sample.engines[0].name.as_bytes(), b"render");
    assert_eq!(sample.engines[0].value, 4_500_000);
    assert!(sample.engines[1].name.as_bytes().is_empty());
    assert!(sample.regions[1].name.as_bytes().is_empty());
}

#[test]
fn resident_aliases_are_normalized_once_in_either_order() {
    for counters in [
        "drm-memory-vram:\t4096 KiB\ndrm-resident-vram:\t4 MiB\n",
        "drm-resident-vram:\t4 MiB\ndrm-memory-vram:\t4194304\n",
        "drm-memory-vram:\t4194304\n",
    ] {
        let mut collector = collector();
        collector.push(&fdinfo("amdgpu", Some("0000:03:00.0"), 42, counters));
        assert_eq!(value(&collector.sample, b"vram", 2), Some(4 << 20));
        assert_eq!(value(&collector.sample, b"vram", 0), None);
        assert_eq!(collector.sample.flags, 0);
    }
}

#[test]
fn conflicting_aliases_never_become_an_invented_residency_total() {
    let sample = collected("drm-memory-vram: 2 MiB\ndrm-resident-vram: 3 MiB\n");
    assert_eq!(value(&sample, b"vram", 2), None);
    assert_ne!(sample.flags & CONFLICT, 0);
    assert!(encoded(&sample).contains(r#""category":"resident","bytes":null"#));
}

#[test]
fn malformed_units_values_and_overflows_remain_unavailable() {
    for text in [
        "",
        "-1",
        "+1",
        "1.5 MiB",
        "1 kB",
        "1 KiB trailing",
        "18446744073709551616",
        "18446744073709551615 KiB",
    ] {
        let sample = collected(&format!("drm-total-vram: {text}\n"));
        assert_eq!(value(&sample, b"vram", 0), None, "{text}");
        assert_ne!(sample.flags & (INVALID_VALUE | OVERFLOW), 0, "{text}");
        assert!(encoded(&sample).contains(r#""category":"total","bytes":null"#));
    }
}

#[test]
fn duplicated_descriptors_are_deduplicated_within_each_device() {
    let mut collector = collector();
    let first = fdinfo("i915", Some("0000:0A:00.0"), 12, "drm-total-memory: 100\n");
    let duplicate = fdinfo("i915", Some("0000:0a:00.0"), 12, "drm-total-memory: 100\n");
    let second = fdinfo("i915", Some("0000:0b:00.0"), 12, "drm-total-memory: 200\n");
    collector.push(&first);
    collector.push(&duplicate);
    collector.push(&second);
    assert_eq!(collector.sample.clients, 2);
    assert_eq!(value(&collector.sample, b"memory", 0), Some(300));
}

#[test]
fn absent_pdev_uses_global_client_identity_without_inventing_a_device() {
    let mut collector = collector();
    let global = fdinfo("panfrost", None, 12, "drm-total-memory: 100\n");
    collector.push(&global);
    collector.push(&global);
    collector.push(&fdinfo(
        "i915",
        Some("0000:00:02.0"),
        12,
        "drm-total-memory: 200\n",
    ));
    assert_eq!(collector.sample.clients, 2);
    assert_eq!(value(&collector.sample, b"memory", 0), Some(300));
}

#[test]
fn missing_or_malformed_identity_is_not_counted_as_client_zero() {
    for text in [
        "drm-driver: i915\ndrm-total-memory: 100\n",
        "drm-client-id: 7\ndrm-total-memory: 100\n",
        "drm-driver: i915\ndrm-client-id: broken\ndrm-total-memory: 100\n",
        "drm-driver: i915\ndrm-client-id: 1\ndrm-client-id: 2\ndrm-total-memory: 100\n",
        "drm-driver: i915\ndrm-client-id: 1\ndrm-pdev:\ndrm-total-memory: 100\n",
    ] {
        let mut collector = collector();
        collector.push(text.as_bytes());
        assert_eq!(collector.sample.clients, 0);
        assert_ne!(collector.sample.flags & IDENTITY_ERROR, 0);
        assert_eq!(value(&collector.sample, b"memory", 0), None);
    }
}

#[test]
fn malformed_pci_identity_cannot_pollute_a_valid_clients_observation() {
    for device in [
        "bad",
        "0000:00:0g.0",
        "0000:00:20.0",
        "0000:00:02.8",
        "00:02.0",
        "0000:00:02.0 extra",
    ] {
        let mut collector = collector();
        collector.push(&fdinfo("i915", Some(device), 7, "drm-total-memory: 100\n"));
        collector.push(&fdinfo(
            "i915",
            Some("0000:00:02.0"),
            7,
            "drm-total-memory: 60\n",
        ));
        assert_eq!(collector.sample.clients, 1, "{device}");
        assert_eq!(value(&collector.sample, b"memory", 0), Some(60), "{device}");
        assert_ne!(collector.sample.flags & IDENTITY_ERROR, 0, "{device}");
    }
}

#[test]
fn clients_beyond_the_identity_bound_are_never_counted_repeatedly() {
    let mut collector = collector();

    for client in 0..CLIENTS + 2 {
        let bytes = fdinfo("i915", None, client as u64, "drm-total-memory: 1\n");
        collector.push(&bytes);
        collector.push(&bytes);
    }

    assert_eq!(usize::from(collector.sample.clients), CLIENTS);
    assert_eq!(value(&collector.sample, b"memory", 0), Some(CLIENTS as u64));
    assert_ne!(collector.sample.flags & CLIENT_LIMIT, 0);
    assert!(encoded(&collector.sample).contains(r#""truncated":true"#));
}

#[test]
fn missing_categories_in_other_clients_are_observed_partial_values() {
    let mut collector = collector();
    collector.push(&fdinfo("i915", None, 1, "drm-total-memory: 100\n"));
    collector.push(&fdinfo("i915", None, 2, "drm-resident-memory: 50\n"));
    let text = encoded(&collector.sample);
    assert_eq!(value(&collector.sample, b"memory", 0), Some(100));
    assert_eq!(value(&collector.sample, b"memory", 2), Some(50));
    assert_eq!(
        text.matches(r#""reason":"missing_client_counters""#)
            .count(),
        2
    );
    assert_eq!(text.matches(r#""reason":"not_reported""#).count(), 3);
}

#[test]
fn summation_overflow_invalidates_only_affected_categories() {
    let mut collector = collector();
    collector.push(&fdinfo(
        "i915",
        None,
        1,
        "drm-total-memory: 18446744073709551615\ndrm-resident-memory: 10\n",
    ));
    collector.push(&fdinfo(
        "i915",
        None,
        2,
        "drm-total-memory: 1\ndrm-resident-memory: 20\n",
    ));
    assert_eq!(value(&collector.sample, b"memory", 0), None);
    assert_eq!(value(&collector.sample, b"memory", 2), Some(30));
    assert_ne!(collector.sample.flags & OVERFLOW, 0);
}
