use super::*;
use std::os::unix::fs::FileExt;

#[test]
fn lazy_mapping_stays_unmapped_until_first_cpu_read() {
    let file = Arc::new(super::super::anonymous_file().unwrap());
    file.set_len(8192).unwrap();
    file.write_all_at(&[42u8; 64], 0).unwrap();

    let map = Mapping::lazy(file.clone(), 8192).unwrap();
    assert!(!map.is_mapped(), "lazy mapping must not mmap on creation");
    assert_eq!(map.mapped_bytes(), 0);
    // Zero-copy fd use and idle discard never trigger mmap.
    assert_eq!(file.metadata().unwrap().len(), 8192);
    map.discard_idle_pages();
    assert!(!map.is_mapped());

    // First CPU read lazily maps and returns the exact bytes.
    let mut out = [0u8; 64];
    assert!(map.copy_rows(0, 64, &mut out, 64, 64, 1));
    assert!(map.is_mapped());
    assert_eq!(map.mapped_bytes(), 8192);
    assert_eq!(out, [42u8; 64]);
}

#[test]
fn lazy_mapping_rejects_empty_pool_eagerly() {
    let file = Arc::new(super::super::anonymous_file().unwrap());
    assert!(Mapping::lazy(file, 0).is_err());
}
