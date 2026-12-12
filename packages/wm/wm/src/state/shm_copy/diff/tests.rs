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

/// Compare the previous paired hash and the runtime-selected path on full damage.
#[test]
#[ignore = "timing, run by hand"]
fn focus_row_speed() {
    use std::hint::black_box;
    use std::time::Instant;

    if !is_x86_feature_detected!("aes") {
        eprintln!("AES unavailable, using the original paired hash");
        return;
    }

    for (width, height) in [(5888usize, 1856), (2944, 928)] {
        let stride = width * 4;
        let image: Vec<_> = (0..stride * height).map(|i| (i * 7 % 251) as u8).collect();
        let mut hashes = Vec::with_capacity(height);
        let mut times = [Vec::new(), Vec::new()];

        for pair in 0..64 {
            for arm in [pair % 2, 1 - pair % 2] {
                hashes.clear();
                let start = Instant::now();
                let pixels = black_box(image.as_slice());
                if arm == 0 {
                    for rows in pixels.chunks_exact(2 * stride) {
                        let (a, b) = rows.split_at(stride);
                        let (first, second) = hash_pair(a, b);
                        hashes.extend([first, second]);
                    }
                } else {
                    assert!(stilra_sys_pixels::row_hash::append(
                        pixels,
                        stride,
                        stride,
                        &mut hashes
                    ));
                }
                black_box(&hashes);
                times[arm].push(start.elapsed().as_micros());
                assert_eq!(hashes.len(), height);
            }
        }
        for (arm, samples) in times.iter_mut().enumerate() {
            samples.sort_unstable();
            eprintln!(
                "{width}x{height} arm {arm}: median {} us, p95 {} us",
                samples[31], samples[60]
            );
        }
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

/// `cargo test --release -p wm --lib diff_speed -- --ignored --nocapture`: the
/// in-place diff against the former kernel copy into scratch, on a 42 MiB pool.
#[test]
#[ignore = "timing, run by hand"]
fn diff_speed() {
    use std::os::unix::fs::FileExt;

    let (width, height) = (5888usize, 1856usize);
    let stride = width * 4;
    let file = stilra_sys::memory::anonymous_file().unwrap();
    let bytes: Vec<u8> = (0..stride * height).map(|i| (i * 7 % 251) as u8).collect();
    file.write_all_at(&bytes, 0).unwrap();
    let map = Mapping::new(&file, bytes.len()).unwrap();
    let rect = Rect::new(0, 0, width as i32, height as i32);
    let mut scratch = vec![0_u8; stride * 16];
    let (mut in_place, mut copied) = (Vec::new(), Vec::new());

    // Alternating rounds share the box's noise; the median and best are compared.
    for _ in 0..60 {
        let start = stilra_sys::time::monotonic_ns();
        std::hint::black_box(diff(&map, 0, stride, rect, &[], 0));
        in_place.push((stilra_sys::time::monotonic_ns() - start) as f64 / 1e6);

        let start = stilra_sys::time::monotonic_ns();
        let mut hashes = Vec::with_capacity(height);

        for first in (0..height).step_by(16) {
            let count = 16.min(height - first);
            let block = &mut scratch[..count * stride];
            assert!(map.copy_rows(first * stride, stride, block, stride, stride, count));
            if !stilra_sys_pixels::row_hash::append(block, stride, stride, &mut hashes) {
                hashes.extend(block.chunks_exact(stride).map(hash));
            }
        }

        std::hint::black_box(hashes);
        copied.push((stilra_sys::time::monotonic_ns() - start) as f64 / 1e6);
    }

    for (name, times) in [
        ("in place", &mut in_place),
        ("kernel copy + hash", &mut copied),
    ] {
        times.sort_by(f64::total_cmp);
        eprintln!(
            "42 MiB diff {name}: median {:.2} ms, best {:.2} ms",
            times[times.len() / 2],
            times[0]
        );
    }
}

#[test]
fn a_changed_byte_changes_the_row_hash_wherever_it_is() {
    let row: Vec<u8> = (0..4372 * 4).map(|i| (i * 7 % 251) as u8).collect();
    let base = hash(&row);
    assert_ne!(base, UNKNOWN);
    assert_eq!(base, hash(&row.clone()));

    for at in [0, 1, 7, 8, 31, 32, 33, 8743, row.len() - 5, row.len() - 1] {
        let mut other = row.clone();
        other[at] ^= 1;
        assert_ne!(base, hash(&other), "byte {at}");
    }

    assert_ne!(hash(&[0; 64]), hash(&[0; 68]));
}

#[test]
fn unknown_rows_get_one_chance_to_recover_before_dense_backoff() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    let tall = Rect::new(0, 0, 1, 8);
    let whole = Rect::new(0, 0, 32, 8);
    let (mut backing, file) = stilra_sys::memory::OutputMemory::new(1024).unwrap();
    let map = Mapping::new(&file, 1024).unwrap();
    let apply = |s: &mut Surface| {
        let result = diff(&map, 0, 128, whole, &s.row_hashes, s.row_epoch);
        s.take_row_diff(result)
    };
    assert_eq!(apply(surface), None);
    assert_eq!(apply(surface), Some(vec![]));
    assert!(surface.diff_proven());
    surface.forget_rows(&[tall]);
    assert!(!surface.diff_proven());
    assert_eq!(apply(surface), None);
    assert!(surface.diff_score > DIFF_OFF);
    backing.fill_pixels(4 * 32, 1, 0xff001122);
    assert_eq!(apply(surface), Some(vec![Rect::new(0, 4, 32, 1)]));
    backing.fill_pixels(0, 256, 0xff010101);
    assert_eq!(apply(surface), None);
    assert_eq!(surface.diff_score, DIFF_RETRY);
}
