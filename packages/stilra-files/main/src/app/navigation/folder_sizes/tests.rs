use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_core::{Column, Entries, Kind, Sort};

use super::{FolderSizes, Scan, record_measurement};

#[test]
fn offscreen_estimate_reorders_and_invalidates_while_settled_scan_stays_put() {
    for settled in [false, true] {
        let mut entries = Entries::default();
        let dirs =
            ["a", "b", "c"].map(|name| entries.push(name.as_ref(), Kind::Directory).unwrap());

        for (id, bytes) in dirs.into_iter().zip([1, 2, 3]) {
            entries.estimate_directory_size(id, bytes);
        }

        entries.view(
            Sort {
                column: Column::Size,
                ..Default::default()
            },
            false,
            "",
        );
        let mut invalidated = false;
        let (_, movement) = record_measurement(&mut entries, dirs[1], Some(4), settled, || {
            invalidated = true;
        })
        .unwrap();
        assert!(invalidated);
        assert_eq!(entries.visible()[0], dirs[0]);
        assert_eq!(movement, (!settled).then_some((1, 2)));
        assert_eq!(entries.visible()[if settled { 1 } else { 2 }], dirs[1]);
        assert_eq!(entries.size(dirs[1]), Some(4));
        assert!(!entries.needs_directory_size(dirs[1]));
    }
}

#[test]
fn concurrent_slots_discard_stale_generations_and_evict_offscreen_rewinds_cursor() {
    let mut entries = Entries::default();
    let d0 = entries.push("d0".as_ref(), Kind::Directory).unwrap();
    let d1 = entries.push("d1".as_ref(), Kind::Directory).unwrap();
    let mut sizes = FolderSizes::default();
    sizes.next = None;

    let stop0 = Arc::new(AtomicBool::new(false));
    let stop1 = Arc::new(AtomicBool::new(false));
    let req0 = sizes.next_id();
    let req1 = sizes.next_id();
    sizes.active.push(Scan {
        generation: 3,
        request_id: req0,
        id: d0,
        stop: stop0.clone(),
    });
    sizes.active.push(Scan {
        generation: 3,
        request_id: req1,
        id: d1,
        stop: stop1.clone(),
    });

    // Stale generation cannot claim an active scan.
    assert!(sizes.take_active(2, req0).is_none());
    assert!(sizes.is_active(d0));

    // When all active scans are visible, evict_offscreen leaves `next` untouched.
    assert!(!sizes.evict_offscreen(&[d0, d1]));
    assert_eq!(sizes.next, None);

    // Evicting offscreen cancels d0, keeps visible d1, and rewinds `next` to Some(0).
    assert!(sizes.evict_offscreen(&[d1]));
    assert_eq!(sizes.next, Some(0));
    assert!(stop0.load(Ordering::Relaxed));
    assert!(!stop1.load(Ordering::Relaxed));
    assert!(!sizes.is_active(d0));
    assert!(sizes.is_active(d1));

    // Exact (generation, request_id) claims d1 cleanly.
    let claimed = sizes.take_active(3, req1).unwrap();
    assert_eq!(claimed.id, d1);
    assert!(sizes.active.is_empty());
}
