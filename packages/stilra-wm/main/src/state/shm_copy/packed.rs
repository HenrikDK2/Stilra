//! Copies of client SHM into packed staging or a fresh image.
use std::fs::File;
use stilra_sys::memory::Mapping;

/// Copy complete rows, omitting any padding between them in the pool.
/// The destination length is exactly the damaged rectangle's byte count.
#[cfg(feature = "unit-tests")]
pub(crate) fn copy_into(
    map: &Mapping,
    file: &File,
    offset: usize,
    stride: usize,
    row: usize,
    dst: &mut [u8],
) -> bool {
    if row == 0 || row > stride || dst.is_empty() || !dst.len().is_multiple_of(row) {
        return false;
    }

    // A previous attempt may have faulted. Leave that view poisoned for its
    // concurrent readers; a fresh view can observe a subsequently regrown file.
    let Ok(recovery) = map.recovery_mapping(file) else {
        return false;
    };
    let map = recovery.as_ref().unwrap_or(map);

    copy_mapping(map, file, offset, stride, row, dst)
}

/// Copy from the view already chosen for a whole import or worker job. A fault
/// during that operation must fail every later part, even if the file regrows.
pub(crate) fn copy_mapping(
    map: &Mapping,
    file: &File,
    offset: usize,
    stride: usize,
    row: usize,
    dst: &mut [u8],
) -> bool {
    if row == 0 || row > stride || dst.is_empty() || !dst.len().is_multiple_of(row) {
        return false;
    }

    let mut sample = stilra_trace::profile::enabled()
        .then(|| {
            let backend = if stride == row && !map.cached_reads_refused() {
                2
            } else if map.sealed() {
                3
            } else {
                7
            };
            crate::profile::pixels::Rows::begin(map, row, stride, dst.len() / row, backend)
        })
        .flatten();

    // One vector for the entire packed range. Keep the cached file read on
    // systems that support it so those pages can stay out of the WM's RSS.
    if stride == row && !map.cached_reads_refused() {
        let len = dst.len();
        let target = std::iter::once([dst, &mut [], &mut []]);
        return map.scatter_rows(file, offset, len, len, target);
    }

    // Guard unsealed reads; a fault permanently rejects this mapping across
    // concurrent copies and retries. Only an unavailable guard uses the kernel.
    let rows = dst.len() / row;
    let read = map.try_read_image(offset, stride, row, rows, |bytes| {
        if row == stride {
            dst.copy_from_slice(bytes);
        } else {
            for (to, from) in dst.chunks_exact_mut(row).zip(bytes.chunks(stride)) {
                to.copy_from_slice(&from[..row]);
            }
        }
    });
    if let Ok(copied) = read {
        return copied;
    }

    if let Some(sample) = &mut sample {
        sample.backend(4);
    }
    if stride == row {
        map.copy_rows(offset, stride, dst, row, row, rows)
    } else {
        map.copy_packed_rows(offset, stride, row, dst)
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::os::unix::fs::FileExt;
    use stilra_sys::memory::{anonymous_file, seal_size};

    #[stilra_unit::test]
    fn packed_and_pitched_copies_stop_at_the_last_visible_byte() {
        for sealed in [false, true] {
            let file = anonymous_file().unwrap();
            file.write_all_at(b"ab1234--5678", 0).unwrap();
            if sealed {
                seal_size(&file).unwrap();
            }
            let map = Mapping::new(&file, 12).unwrap();
            let mut out = [0; 8];

            for _ in 0..2 {
                assert!(copy_into(&map, &file, 4, 4, 4, &mut out));
                assert_eq!(&out, b"34--5678");
                assert!(copy_into(&map, &file, 2, 6, 4, &mut out));
                assert_eq!(&out, b"12345678");
            }

            assert!(!copy_into(&map, &file, 3, 6, 4, &mut out));
            assert!(!copy_into(&map, &file, 2, 6, 4, &mut out[..7]));
        }
    }

    #[stilra_unit::test]
    fn a_truncated_pitched_source_fails_the_copy() {
        let file = anonymous_file().unwrap();
        file.set_len(8192).unwrap();
        let map = Mapping::new(&file, 8192).unwrap();
        file.set_len(4096).unwrap();

        for _ in 0..3 {
            assert!(!copy_into(&map, &file, 0, 4096, 4, &mut [0; 8]));
        }
    }

    #[stilra_unit::test]
    fn guarded_pitched_copies_match_each_source_byte() {
        for width in [4, 31, 4096] {
            for rows in [1, 2, 127, 128, 129, 257] {
                let (offset, stride) = (19, width + 13);
                let length = offset + (rows - 1) * stride + width;
                let source: Vec<u8> = (0..length).map(|byte| (byte * 7) as u8).collect();
                let expected: Vec<u8> = (0..rows)
                    .flat_map(|row| {
                        source[offset + row * stride..offset + row * stride + width]
                            .iter()
                            .copied()
                    })
                    .collect();
                let file = anonymous_file().unwrap();
                file.write_all_at(&source, 0).unwrap();
                let map = Mapping::new(&file, length).unwrap();
                let mut out = vec![99; rows * width];
                for _ in 0..2 {
                    assert!(copy_into(&map, &file, offset, stride, width, &mut out));
                    assert_eq!(out, expected);
                }
                assert!(!copy_into(&map, &file, offset + 1, stride, width, &mut out));
                assert!(!copy_into(&map, &file, usize::MAX, stride, width, &mut out));
                assert!(!copy_into(&map, &file, 0, width - 1, width, &mut out));
            }
        }
    }
}
