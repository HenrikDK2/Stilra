use super::*;
use crate::state::Surface;

#[stilra_unit::test]
fn unknown_rows_get_one_chance_to_recover_before_dense_backoff() {
    let mut surface = RowHistory::default();
    let tall = Rect::new(0, 0, 1, 8);
    let whole = Rect::new(0, 0, 32, 8);
    let (mut backing, file) = stilra_sys::memory::OutputMemory::new(1024).unwrap();
    let map = Mapping::new(&file, 1024).unwrap();
    let apply = |s: &mut RowHistory| {
        let result = diff(&map, 0, 128, whole, s.hashes(), s.epoch());
        s.install(result.unwrap())
    };
    assert_eq!(apply(&mut surface), None);
    assert_eq!(apply(&mut surface), Some(vec![]));
    assert!(surface.proven());
    surface.uploaded(&[tall]);
    assert!(!surface.proven());
    assert_eq!(apply(&mut surface), None);
    assert!(surface.score > DIFF_OFF);
    backing.fill_pixels(4 * 32, 1, 0xff001122);
    assert_eq!(apply(&mut surface), Some(vec![Rect::new(0, 4, 32, 1)]));
    backing.fill_pixels(0, 256, 0xff010101);
    assert_eq!(apply(&mut surface), None);
    assert_eq!(surface.score, DIFF_RETRY);
}

fn with_image(test: impl FnOnce(&mut Surface, &Buffer, Rect)) {
    use wayland_server::Resource;
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, 512, 512);
    let bounds = Rect::new(0, 0, buffer.w, buffer.h);
    assert_eq!(
        surface
            .image
            .upload
            .rows
            .bands(PendingRows::Inline, &[bounds], bounds, &buffer, || Some(
                &buffer.map
            )),
        Ok(None)
    );
    test(surface, &buffer, bounds);
}

// Compute against the worker's snapshot and hold the reply until a later commit.
fn unchanged(rows: &RowHistory, buffer: &Buffer, bounds: Rect) -> RowDiff {
    let request = rows.request(&[bounds], bounds, buffer.offset).unwrap();
    let result = diff(
        &buffer.map,
        request.source,
        buffer.stride,
        request.rect,
        &request.previous,
        request.epoch,
    )
    .unwrap();
    assert_eq!(result.bands, Some(Vec::new()));
    result
}

#[stilra_unit::test]
fn late_hash_only_work_cannot_skip_a_copy_after_partial_or_full_invalidation() {
    use std::os::unix::fs::FileExt;
    for full in [false, true] {
        with_image(|surface, buffer, bounds| {
            let epoch = surface.image.upload.rows.epoch();
            let late = unchanged(&surface.image.upload.rows, buffer, bounds);
            let before = surface.image.upload.rows.hashes().to_vec();
            if full {
                surface.forget_row_hashes();
                assert!(surface.image.upload.rows.hashes().is_empty());
            } else {
                surface
                    .image
                    .upload
                    .rows
                    .uploaded(&[Rect::new(30, 77, 12, 1)]);
                let mut expected = before.clone();
                expected[77] = UNKNOWN;
                assert_eq!(surface.image.upload.rows.hashes(), expected);
            }
            assert_eq!(surface.image.upload.rows.epoch(), epoch + 1);
            buffer
                .file
                .write_all_at(&[31], (77 * buffer.stride) as u64)
                .unwrap();
            let rows = &mut surface.image.upload.rows;
            assert_eq!(
                rows.bands(PendingRows::Hashed(late), &[bounds], bounds, buffer, || {
                    Some(&buffer.map)
                }),
                Ok(None)
            );
            assert_ne!(rows.hashes()[77], before[77]);
            assert_eq!(rows.epoch(), epoch + 2);
            assert!(!rows.hashes().is_empty() && !rows.hashes().contains(&UNKNOWN));
            assert!(!rows.proven());
            let next = unchanged(rows, buffer, bounds);
            assert_eq!(
                rows.bands(
                    PendingRows::Hashed(next),
                    &[bounds],
                    bounds,
                    buffer,
                    || panic!("already hashed")
                ),
                Ok(Some(vec![]))
            );
            assert_eq!(rows.epoch(), epoch + 3);
            assert!(rows.proven());
        });
    }
}

#[stilra_unit::test]
fn unchanged_hashes_still_supersede_older_copies_and_failed_reads_do_not_commit() {
    with_image(|surface, buffer, bounds| {
        let rows = &mut surface.image.upload.rows;
        let epoch = rows.epoch();
        let late = unchanged(rows, buffer, bounds);
        let before = rows.hashes().to_vec();
        assert_eq!(
            rows.bands(PendingRows::Inline, &[bounds], bounds, buffer, || None),
            Err(())
        );
        assert_eq!(rows.epoch(), epoch);
        rows.copied(Some(unchanged(rows, buffer, bounds)));
        assert_eq!(rows.hashes(), before);
        assert_eq!(rows.epoch(), epoch + 1);
        rows.copied(Some(late));
        assert!(rows.hashes().is_empty());
        assert_eq!(rows.epoch(), epoch + 2);
        assert_eq!(
            rows.bands(PendingRows::Copied, &[bounds], bounds, buffer, || panic!(
                "already copied"
            )),
            Ok(None)
        );
        assert_eq!(rows.epoch(), epoch + 2);
    });
}

#[stilra_unit::test]
fn unchanged_diff_reuses_baseline_arc_without_reallocating() {
    use std::os::unix::fs::FileExt;

    with_image(|surface, buffer, bounds| {
        let rows = &mut surface.image.upload.rows;
        let baseline_ptr = Arc::as_ptr(&rows.hashes);

        // Worker request shares the baseline Arc without cloning the Vec.
        let request = rows.request(&[bounds], bounds, buffer.offset).unwrap();
        assert_eq!(Arc::as_ptr(&request.previous), baseline_ptr);

        // Unchanged diff returns the exact same Arc without allocating a new hash Vec.
        let found = super::super::diff_with_abort(super::super::DiffParams {
            map: &buffer.map,
            source: request.source,
            stride: buffer.stride,
            rect: request.rect,
            previous: &request.previous,
            previous_arc: Some(&request.previous),
            epoch: request.epoch,
            allow_abort: request.allow_abort,
        })
        .unwrap();
        assert_eq!(found.bands, Some(Vec::new()));
        assert_eq!(Arc::as_ptr(&found.hashes), baseline_ptr);
        assert_eq!(rows.install(found), Some(Vec::new()));
        assert_eq!(Arc::as_ptr(&rows.hashes), baseline_ptr);

        // Inline unchanged diff also preserves the baseline Arc pointer.
        assert_eq!(
            rows.bands(PendingRows::Inline, &[bounds], bounds, buffer, || Some(
                &buffer.map
            )),
            Ok(Some(Vec::new()))
        );
        assert_eq!(Arc::as_ptr(&rows.hashes), baseline_ptr);

        // Changing one row allocates a fresh hash table and reports only that band.
        buffer
            .file
            .write_all_at(&[42], (100 * buffer.stride) as u64)
            .unwrap();
        let bands = rows
            .bands(PendingRows::Inline, &[bounds], bounds, buffer, || {
                Some(&buffer.map)
            })
            .unwrap();
        assert_eq!(bands, Some(vec![Rect::new(0, 100, buffer.w, 1)]));
        assert_ne!(Arc::as_ptr(&rows.hashes), baseline_ptr);
    });
}
