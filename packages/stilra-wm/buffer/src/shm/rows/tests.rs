use super::*;

#[test]
fn full_damage_on_alternating_windows_keeps_only_changed_rows() {
    use std::os::unix::fs::FileExt;

    // Unaligned offset, partial final block, no padding after the last row.
    let (width, stride, rows) = (132, 160, 17);
    let span = (rows - 1) * stride + width;
    let rect = Rect::new(0, 0, (width / 4) as i32, rows as i32);
    let file = stilra_sys::memory::anonymous_file().unwrap();
    let offsets = [4, span + 8];
    file.write_all_at(&vec![0; offsets[1] + span], 0).unwrap();
    let map = Mapping::new(&file, offsets[1] + span).unwrap();
    let read = |offset, previous: &[u64]| diff(&map, offset, stride, rect, previous, 0).unwrap();
    let mut tables = offsets.map(|offset| read(offset, &[]).hashes);

    for turn in 0..4 {
        let window = turn % 2;
        let offset = offsets[window];
        file.write_all_at(&[1], (offset + width) as u64).unwrap();
        assert_eq!(read(offset, &tables[window]).bands, Some(vec![]));

        for at in [0, span - 1] {
            file.write_all_at(&[turn as u8 + 1], (offset + at) as u64)
                .unwrap();
        }
        let result = read(offset, &tables[window]);
        assert_eq!(
            result.bands,
            Some(vec![Rect::new(0, 0, 33, 1), Rect::new(0, 16, 33, 1)])
        );
        tables[window] = result.hashes;
    }
}

#[test]
fn paired_rows_hash_as_single_rows() {
    let first: Vec<u8> = (0..4372 * 4 + 3).map(|i| (i * 7 % 251) as u8).collect();
    let second: Vec<u8> = first.iter().rev().copied().collect();

    assert_eq!(hash_pair(&first, &second), (hash(&first), hash(&second)));
    assert_eq!(hash_pair(&[], &[]), (hash(&[]), hash(&[])));
}

#[test]
fn diff_reads_unsealed_pools_in_place() {
    use std::os::unix::fs::FileExt;

    let (stride, rows) = (64usize, 6usize);
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len((stride * rows) as u64).unwrap();
    file.write_all_at(&vec![9; stride * rows], 0).unwrap();
    let map = Mapping::new(&file, stride * rows).unwrap();
    let rect = Rect::new(0, 0, 8, rows as i32);
    let first = diff(&map, 0, stride, rect, &[], 0).unwrap();
    assert_eq!(first.hashes.len(), rows);

    file.write_all_at(&[1], (3 * stride) as u64).unwrap();
    let second = diff(&map, 0, stride, rect, &first.hashes, 0).unwrap();
    assert_eq!(second.bands, Some(vec![Rect::new(0, 3, 8, 1)]));
}

#[test]
fn a_changed_byte_changes_the_row_hash_wherever_it_is() {
    let row: Vec<u8> = (0..4372 * 4).map(|i| (i * 7 % 251) as u8).collect();
    let base = hash(&row);
    assert_ne!(base, UNKNOWN);
    let copy = row.clone();
    assert_eq!(base, hash(&copy));

    for at in [0, 1, 7, 8, 31, 32, 33, 8743, row.len() - 5, row.len() - 1] {
        let mut other = row.clone();
        other[at] ^= 1;
        assert_ne!(base, hash(&other), "byte {at}");
    }

    assert_ne!(hash(&[0; 64]), hash(&[0; 68]));
}

#[test]
fn early_exit_stops_past_half_changed_and_keeps_exact_half_equivalence() {
    use std::os::unix::fs::FileExt;

    let (width, stride, rows) = (128usize, 128usize, 256usize);
    let len = stride * rows;
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(len as u64).unwrap();
    file.write_all_at(&vec![0; len], 0).unwrap();
    let map = Mapping::new(&file, len).unwrap();
    let rect = Rect::new(0, 0, (width / 4) as i32, rows as i32);

    let (base, hashed) = diff_counted(DiffParams {
        spare: &mut Default::default(),
        map: &map,
        source: 0,
        stride,
        rect,
        previous: &[],
        previous_arc: None,
        epoch: 0,
        allow_abort: true,
    });
    let base = base.unwrap();
    assert_eq!(hashed, rows);

    // Exactly 50% changed: must hash every row and return exact bands.
    file.write_all_at(&vec![1; stride * (rows / 2)], 0).unwrap();
    let (half, half_hashed) = diff_counted(DiffParams {
        spare: &mut Default::default(),
        map: &map,
        source: 0,
        stride,
        rect,
        previous: &base.hashes,
        previous_arc: None,
        epoch: 0,
        allow_abort: true,
    });
    let half = half.unwrap();
    assert_eq!(half_hashed, rows);
    assert_eq!(
        half.bands,
        Some(vec![Rect::new(0, 0, 32, (rows / 2) as i32)])
    );

    // All rows changed with allow_abort=false (score > 1): preserves full baseline.
    file.write_all_at(&vec![2; len], 0).unwrap();
    let (kept, kept_hashed) = diff_counted(DiffParams {
        spare: &mut Default::default(),
        map: &map,
        source: 0,
        stride,
        rect,
        previous: &base.hashes,
        previous_arc: None,
        epoch: 0,
        allow_abort: false,
    });
    let kept = kept.unwrap();
    assert_eq!(kept_hashed, rows);
    assert_eq!(kept.hashes.len(), rows);
    assert!(kept.bands.is_none());

    // All rows changed with allow_abort=true (score <= 1): aborts early.
    let (full, full_hashed) = diff_counted(DiffParams {
        spare: &mut Default::default(),
        map: &map,
        source: 0,
        stride,
        rect,
        previous: &base.hashes,
        previous_arc: None,
        epoch: 0,
        allow_abort: true,
    });
    let full = full.unwrap();
    assert!(full.bands.is_none());
    assert!(full.hashes.is_empty());
    assert!(
        full_hashed <= rows / 2 + BATCH_ROWS && full_hashed < rows,
        "expected early exit, hashed {full_hashed} of {rows}"
    );

    // All-unknown baseline still hashes every row to reseed.
    let unknowns = vec![UNKNOWN; rows];
    let (reseed, reseed_hashed) = diff_counted(DiffParams {
        spare: &mut Default::default(),
        map: &map,
        source: 0,
        stride,
        rect,
        previous: &unknowns,
        previous_arc: None,
        epoch: 0,
        allow_abort: true,
    });
    let reseed = reseed.unwrap();
    assert_eq!(reseed_hashed, rows);
    assert_eq!(reseed.hashes.len(), rows);
    assert!(reseed.bands.is_none());
}
