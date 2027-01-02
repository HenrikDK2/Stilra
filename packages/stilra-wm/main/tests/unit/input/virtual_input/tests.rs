use std::io::Write;
use std::os::unix::fs::FileExt;
use wm::testing::internals::input::virtual_input::{MAX_VIRTUAL_KEYMAP_BYTES, copy_sealed_keymap};

#[stilra_unit::test]
fn copy_sealed_keymap_rejects_zero_oversized_and_truncated_inputs() {
    let mut src = stilra_sys::memory::anonymous_file().unwrap();
    src.write_all(b"xkb_keymap {}").unwrap();

    assert!(copy_sealed_keymap(&src, 0).is_err());
    assert!(copy_sealed_keymap(&src, MAX_VIRTUAL_KEYMAP_BYTES + 1).is_err());
    assert!(copy_sealed_keymap(&src, 64).is_err());
}

#[stilra_unit::test]
fn copy_sealed_keymap_isolates_from_source_truncation() {
    let payload = b"xkb_keymap { xkb_keycodes {}; }\0";
    let mut src = stilra_sys::memory::anonymous_file().unwrap();
    src.write_all(payload).unwrap();

    let mut sealed = copy_sealed_keymap(&src, payload.len() as u32).unwrap();
    src.set_len(0).unwrap();

    let mut read_back = vec![0u8; payload.len()];
    sealed.read_exact_at(&mut read_back, 0).unwrap();
    assert_eq!(read_back, payload);
    assert!(sealed.set_len(0).is_err());
    assert!(sealed.write_all(b"x").is_err());
}
