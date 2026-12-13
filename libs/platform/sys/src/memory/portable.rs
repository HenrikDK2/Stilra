//! Private benchmark fixtures only. Positional I/O changes the cost of SHM imports.
use std::{fs::File, os::unix::fs::FileExt, sync::OnceLock};

pub(super) fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        crate::fixture_var!("STILRA_BENCH_SHM_PREAD").is_some_and(|value| value == "1")
            && super::scatter::missing_process_vm()
    })
}

/// The caller checks the rectangle against the mapping. A short file fails safely.
pub(super) fn read(file: &File, offset: usize, dst: &mut [u8]) -> bool {
    file.read_exact_at(dst, offset as u64).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{Mapping, anonymous_file};
    use std::io::Seek;

    fn pool() -> (File, Mapping) {
        let file = anonymous_file().unwrap();
        file.write_all_at(b"_abc_def_ghi", 0).unwrap();
        let mut map = Mapping::new(&file, 12).unwrap();
        // Exercise the private path even on machines that support process_vm.
        map.portable = Some(file.try_clone().unwrap());
        (file, map)
    }

    #[test]
    fn copied_rows_keep_original_file_and_preserve_padding() {
        let (mut file, map) = pool();
        let mut dst = [0; 11];
        assert!(map.copy_rows(1, 4, &mut dst, 4, 3, 3));
        assert_eq!(&dst, b"abc\0def\0ghi");
        assert_eq!(file.stream_position().unwrap(), 0);
        drop(file);
        let mut packed = [0; 9];
        assert!(map.copy_packed_rows(1, 4, 3, &mut packed));
        assert_eq!(&packed, b"abcdefghi");
        assert!(map.take_read());
    }

    #[test]
    fn scatter_uses_mapping_owner_and_rejects_bad_rows() {
        let (_, map) = pool();
        let other = anonymous_file().unwrap();
        other.write_all_at(&[0; 12], 0).unwrap();
        let mut left = [0; 1];
        let mut right = [0; 2];
        let row = [&mut left[..], &mut [][..], &mut right[..]];
        assert!(map.scatter_rows(&other, 5, 3, 3, [row].into_iter()));
        assert_eq!(&left, b"d");
        assert_eq!(&right, b"ef");
        let row = [&mut left[..], &mut [][..], &mut right[..]];
        assert!(!map.scatter_rows(&other, 1, 4, 4, [row].into_iter()));
    }

    #[test]
    fn short_files_and_out_of_bounds_copies_fail() {
        let (file, map) = pool();
        file.set_len(32).unwrap();
        assert!(!map.copy_rows(12, 1, &mut [0], 1, 1, 1));
        assert!(!map.copy_packed_rows(usize::MAX, 1, 1, &mut [0]));
        assert!(!map.copy_rows(0, 4, &mut [0; 4], 4, 3, 2));
        file.set_len(2).unwrap();
        assert!(!map.copy_rows(0, 4, &mut [0; 4], 4, 4, 1));
        assert!(!map.copy_packed_rows(0, 4, 3, &mut [0; 3]));
        let mut dst = [0; 3];
        let row = [&mut dst[..], &mut [][..], &mut [][..]];
        assert!(!map.scatter_rows(&file, 0, 4, 3, [row].into_iter()));
    }
}
