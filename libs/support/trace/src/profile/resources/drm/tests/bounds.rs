//! Fixed capacities make incomplete observations visible and bound recorder storage.
use super::super::super::{DEFAULT_HZ, MAX_ROWS_PER_TICK, Row, WINDOW_S};
use super::super::{
    ENGINE_LIMIT, FD_LIMIT, FDINFO_BYTES, FDINFO_ERROR, FDS, Inventory, NAME_LIMIT, REGION_LIMIT,
    Sample, inventory, read,
};
use super::{collected, collector, encoded, fdinfo, value};
use std::io::Cursor;

#[test]
fn additional_regions_and_engines_are_explicitly_truncated() {
    let sample = collected(concat!(
        "drm-total-vram: 100\n",
        "drm-total-gtt: 200\n",
        "drm-total-cpu: 300\n",
        "drm-total-a: 1\n",
        "drm-total-b: 2\n",
        "drm-engine-render: 100 ns\n",
        "drm-engine-copy: 200 ns\n",
        "drm-engine-compute: 300 ns\n",
    ));
    assert_eq!(value(&sample, b"vram", 0), Some(100));
    assert_eq!(value(&sample, b"gtt", 0), Some(200));
    assert_eq!(value(&sample, b"cpu", 0), Some(300));
    assert_eq!(value(&sample, b"a", 0), Some(1));
    assert_eq!(value(&sample, b"b", 0), None);
    assert_ne!(sample.flags & REGION_LIMIT, 0);
    assert_ne!(sample.flags & ENGINE_LIMIT, 0);
    let text = encoded(&sample);
    assert!(text.contains(r#""truncated":true"#));
    assert!(text.contains("memory_region_limit"));
    assert!(text.contains("engine_limit"));
}

#[test]
fn overlong_names_are_rejected_instead_of_colliding_after_truncation() {
    let name = "a".repeat(24);
    let sample = collected(&format!(
        "drm-total-{name}x: 100\ndrm-total-{name}y: 200\ndrm-total-vram: 300\n"
    ));
    assert_ne!(sample.flags & NAME_LIMIT, 0);
    assert_eq!(value(&sample, b"vram", 0), Some(300));
    assert!(sample.regions[1].name.as_bytes().is_empty());
}

#[test]
fn descriptor_storage_stops_at_its_bound_and_marks_the_inventory() {
    let mut inventory = Inventory::default();

    for fd in 0..FDS {
        assert!(inventory::insert(&mut inventory, fd as u32));
    }

    assert_eq!(inventory.flags, 0);
    assert!(!inventory::insert(&mut inventory, 1000));
    assert_eq!(inventory.len, FDS);
    assert_ne!(inventory.flags & FD_LIMIT, 0);
}

#[test]
fn exact_buffer_size_is_complete_but_a_cut_numeric_line_is_not_parsed() {
    let exact = vec![b'\n'; FDINFO_BYTES];
    let mut buffer = [0; FDINFO_BYTES + 1];
    let (bytes, truncated) = inventory::bounded(&mut Cursor::new(&exact), &mut buffer).unwrap();
    assert_eq!(bytes.len(), FDINFO_BYTES);
    assert!(!truncated);
    let mut long = fdinfo("i915", None, 7, "");
    long.resize(FDINFO_BYTES - 20, b'x');
    long.push(b'\n');
    long.extend_from_slice(b"drm-total-memory: 123456789\n");
    let (bytes, truncated) = inventory::bounded(&mut Cursor::new(&long), &mut buffer).unwrap();
    assert!(truncated);
    let mut collector = collector();
    collector.push(bytes);
    assert_eq!(value(&collector.sample, b"memory", 0), None);
}

#[test]
fn unreadable_fdinfo_is_unavailable_instead_of_an_observed_zero() {
    let inventory = Inventory {
        len: 1,
        observed_ns: 1,
        ..Inventory::default()
    };
    let sample = read(u32::MAX, &inventory, 1);
    assert_ne!(sample.flags & FDINFO_ERROR, 0);
    assert_eq!(sample.clients, 0);
    let text = encoded(&sample);
    assert!(text.contains(r#""status":"unavailable""#));
    assert!(text.contains("fdinfo_unavailable"));
    assert!(text.contains(r#""gpu_memory_bytes":{}"#));
}

#[test]
fn richer_categories_keep_the_thirty_second_ring_storage_bounded() {
    let row = size_of::<Row>();
    let default_ring = row * WINDOW_S as usize * MAX_ROWS_PER_TICK * DEFAULT_HZ as usize;
    let max_ring = row * WINDOW_S as usize * MAX_ROWS_PER_TICK * 10;
    // At most 96 bytes above the previous 312-byte row on the supported x86_64 target.
    assert!(row <= 408);
    assert!(default_ring <= 1_175_040);
    assert!(max_ring <= 2_937_600);
    println!(
        "ROLLING_DRM_LAYOUT row={row} sample={} inventory={} default_ring={default_ring} max_ring={max_ring}",
        size_of::<Sample>(),
        size_of::<Inventory>()
    );
}
