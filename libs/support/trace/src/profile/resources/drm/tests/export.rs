//! Export limits and unknown values alongside the compatibility maps.
use super::super::{Collector, Inventory, STALE_INVENTORY, Sample};
use super::{collected, collector, encoded, fdinfo};

#[test]
fn aggregate_export_preserves_categories_and_observed_zero_without_fake_identity() {
    let sample = collected("drm-total-vram: 200\ndrm-resident-vram: 0\n");
    let text = encoded(&sample);
    assert!(text.contains(r#""scope":"process_region_aggregate""#));
    assert!(text.contains(r#""clients":null"#));
    assert!(text.contains(r#""unique_physical_bytes":false"#));
    assert!(text.contains(r#""rolling/aggregate/drm-total-vram":200"#));
    assert!(text.contains(r#""rolling/aggregate/drm-resident-vram":0"#));
    assert!(!text.contains("rolling/0/"));
    assert!(text.contains(
        r#""category":"shared","bytes":null,"status":"unavailable","reason":"not_reported""#
    ));
    assert!(text.contains(r#""category":"resident","bytes":0,"status":"partial""#));
    assert!(text.contains(r#""fds":32,"clients":16,"regions":4,"engines":2,"name_bytes":24,"fdinfo_bytes":4096,"scanned_fds":512"#));
    println!("ROLLING_DRM_JSON={text}");
}

#[test]
fn alias_export_uses_only_the_canonical_resident_category() {
    let mut collector = collector();
    collector.push(&fdinfo(
        "amdgpu",
        None,
        3,
        "drm-memory-vram: 10 KiB\ndrm-resident-vram: 10240\n",
    ));
    let text = encoded(&collector.sample);
    assert!(text.contains(r#""rolling/aggregate/drm-resident-vram":10240"#));
    assert!(!text.contains("drm-memory-vram"));
    assert_eq!(text.matches(r#""category":"resident""#).count(), 1);
}

#[test]
fn unmeasured_and_cached_observations_keep_their_evidence_limits() {
    let absent = encoded(&Sample::default());
    assert!(absent.contains(r#""status":"unavailable""#));
    assert!(absent.contains(r#""observed_ns":null"#));
    assert!(absent.contains("not_sampled"));
    let mut collector = Collector::new(
        2,
        &Inventory {
            len: 1,
            observed_ns: 1,
            ..Inventory::default()
        },
    );
    collector.push(&fdinfo("i915", None, 7, "drm-total-memory: 10\n"));
    assert_ne!(collector.sample.flags & STALE_INVENTORY, 0);
    let cached = encoded(&collector.sample);
    assert!(cached.contains(r#""observed_ns":2,"fd_inventory_ns":1"#));
    assert!(cached.contains("cached_descriptor_inventory"));
    assert!(cached.contains(r#""reason":"incomplete_fdinfo""#));
}
