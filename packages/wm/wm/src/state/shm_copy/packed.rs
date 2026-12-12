//! Copies of client SHM into packed staging or a fresh image.
use std::fs::File;
use stilra_sys::memory::Mapping;

/// Copy complete rows, omitting any padding between them in the pool.
/// The destination length is exactly the damaged rectangle's byte count.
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

    let _rows = stilra_trace::profile::enabled().then(|| {
        let backend = if stride == row && !map.cached_reads_refused() {
            2
        } else if map.sealed() {
            3
        } else {
            4
        };
        crate::profile::pixels::Rows::begin(map, row, stride, dst.len() / row, backend)
    });

    // One vector for the entire packed range. Keep the cached file read on
    // systems that support it so those pages can stay out of the WM's RSS.
    if stride == row && !map.cached_reads_refused() {
        let len = dst.len();
        let target = std::iter::once([dst, &mut [], &mut []]);
        return map.scatter_rows(file, offset, len, len, target);
    }

    // Only borrow shrink-sealed pools. A kernel copy from a shrinkable pool
    // must keep failing on truncation, including retries after a worker fault.
    let rows = dst.len() / row;
    let Some(bytes) = map.image(offset, stride, row, rows) else {
        return if stride == row {
            map.copy_rows(offset, stride, dst, row, row, rows)
        } else {
            map.copy_packed_rows(offset, stride, row, dst)
        };
    };

    if row == stride {
        dst.copy_from_slice(bytes);
    } else {
        for (to, from) in dst.chunks_exact_mut(row).zip(bytes.chunks(stride)) {
            to.copy_from_slice(&from[..row]);
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::FileExt;
    use stilra_sys::memory::{anonymous_file, seal_size};

    #[test]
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

    #[test]
    fn a_truncated_pitched_source_fails_the_copy() {
        let file = anonymous_file().unwrap();
        file.set_len(8192).unwrap();
        let map = Mapping::new(&file, 8192).unwrap();
        file.set_len(4096).unwrap();

        assert!(!copy_into(&map, &file, 0, 4096, 4, &mut [0; 8]));
    }
}
