//! Unit tests for page-aligned `OutputMemory::wayland_pool` backing files.
use super::*;

#[test]
fn wayland_pool_rounds_file_len_to_page_while_preserving_logical_bounds() {
    for logical in [1usize, 400, 4095, 4096, 4097, 3 * 4096 + 100] {
        let (mut memory, file) = OutputMemory::wayland_pool(logical).unwrap();
        let expected_file_len = logical.next_multiple_of(4096) as u64;

        assert_eq!(file.metadata().unwrap().len(), expected_file_len);
        assert!(shareable_pool(&file, logical));
        assert!(memory.copy(0, &[0xAB; 1]).is_ok());
        assert!(memory.copy(logical - 1, &[0xCD; 1]).is_ok());
        assert!(
            memory.copy(logical, &[0xEF; 1]).is_err(),
            "logical bound must remain {logical}"
        );
    }

    // Overflowing size fails cleanly instead of panicking.
    assert!(OutputMemory::wayland_pool(usize::MAX).is_err());
}

#[test]
fn output_memory_new_keeps_exact_file_len() {
    let (_memory, file) = OutputMemory::new(400).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 400);
}
