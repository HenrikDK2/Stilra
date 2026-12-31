//! Unit/integration tests for progressive folder sizes, row stability, and idle lookahead tracking.

use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use files_core::{
    Column, Entries, Kind, Sort,
    folder_sizes::{FolderSizes, Scan, record_measurement, record_progress},
};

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
    assert!(sizes.evict_offscreen(&[d0, d1]).is_empty());
    assert_eq!(sizes.next, None);

    // Evicting offscreen cancels d0, keeps visible d1, and rewinds `next` to Some(0).
    assert_eq!(sizes.evict_offscreen(&[d1]), vec![d0]);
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

#[test]
fn progressive_updates_do_not_jump_rows_until_final_measurement() {
    let mut entries = Entries::default();
    let alpha = entries.push("alpha".as_ref(), Kind::Directory).unwrap();
    let beta = entries.push("beta".as_ref(), Kind::Directory).unwrap();
    entries.set_directory_size(beta, Some(100));
    entries.view(
        Sort {
            column: Column::Size,
            ..Default::default()
        },
        false,
        "",
    );
    assert_eq!(entries.visible(), &[beta, alpha]);

    let mut invalidations = 0usize;
    let first_blank = record_progress(&mut entries, alpha, 20, || invalidations += 1).unwrap();
    assert!(first_blank);
    assert_eq!(invalidations, 1);
    assert_eq!(entries.size(alpha), Some(20));
    assert!(entries.needs_directory_size(alpha));
    assert_eq!(entries.visible(), &[beta, alpha]);

    let second_blank = record_progress(&mut entries, alpha, 40, || invalidations += 1).unwrap();
    assert!(!second_blank);
    assert_eq!(invalidations, 2);
    assert_eq!(entries.size(alpha), Some(40));
    assert_eq!(entries.visible(), &[beta, alpha]);

    // Final total moves `alpha` once into sorted order before `beta(100)`.
    let (final_blank, movement) =
        record_measurement(&mut entries, alpha, Some(50), false, || invalidations += 1).unwrap();
    assert!(!final_blank);
    assert_eq!(movement, Some((1, 0)));
    assert_eq!(entries.visible(), &[alpha, beta]);
    assert_eq!(entries.size(alpha), Some(50));
    assert!(!entries.needs_directory_size(alpha));
}

#[test]
fn idle_lookahead_picks_uncached_visible_subfolders_and_cancels_immediately() {
    let mut entries = Entries::default();
    let file = entries.push("readme.txt".as_ref(), Kind::File).unwrap();
    let cached = entries.push("cached".as_ref(), Kind::Directory).unwrap();
    let cold = entries.push("cold".as_ref(), Kind::Directory).unwrap();
    let second = entries.push("second".as_ref(), Kind::Directory).unwrap();
    let visible = [file, cached, cold, second];
    let is_cached = |path: &Path| path == Path::new("/root/cached");

    let mut sizes = FolderSizes::default();
    let picked = sizes
        .next_lookahead_candidate(&entries, &visible, Path::new("/root"), is_cached)
        .unwrap();
    assert_eq!(picked, (cold, Path::new("/root/cold").to_owned()));

    let stop_cold = Arc::new(AtomicBool::new(false));
    let req_cold = sizes.next_id();
    sizes.lookahead.push(Scan {
        generation: 1,
        request_id: req_cold,
        id: cold,
        stop: stop_cold.clone(),
    });

    // Second slot picks `second` while `cold` is active.
    let next = sizes
        .next_lookahead_candidate(&entries, &visible, Path::new("/root"), is_cached)
        .unwrap();
    assert_eq!(next, (second, Path::new("/root/second").to_owned()));

    // Immediate cancellation via AtomicBool drains lookahead and flips stop flag.
    sizes.cancel_lookahead();
    assert!(stop_cold.load(Ordering::Relaxed));
    assert!(sizes.lookahead.is_empty());

    // Once marked done, `cold` is not re-picked until invalidated.
    sizes.lookahead_done.insert(cold);
    let after_done = sizes
        .next_lookahead_candidate(&entries, &visible, Path::new("/root"), is_cached)
        .unwrap();
    assert_eq!(after_done.0, second);

    sizes.invalidate(Some(cold));
    let after_invalidate = sizes
        .next_lookahead_candidate(&entries, &visible, Path::new("/root"), is_cached)
        .unwrap();
    assert_eq!(after_invalidate.0, cold);
}
