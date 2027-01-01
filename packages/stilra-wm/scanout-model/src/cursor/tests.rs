use super::{LEGACY_SIZE, MAX_CURSOR_SIZE, sanitize_cursor_size, validate_pitch};

#[test]
fn sanitize_cursor_size_bounds_extreme_and_zero_capabilities() {
    assert_eq!(sanitize_cursor_size(None), LEGACY_SIZE);
    assert_eq!(sanitize_cursor_size(Some((0, 64))), LEGACY_SIZE);
    assert_eq!(sanitize_cursor_size(Some((64, 0))), LEGACY_SIZE);
    assert_eq!(
        sanitize_cursor_size(Some((MAX_CURSOR_SIZE + 1, 64))),
        LEGACY_SIZE
    );
    assert_eq!(sanitize_cursor_size(Some((u64::MAX, 64))), LEGACY_SIZE);
    assert_eq!(sanitize_cursor_size(Some((256, 256))), (256, 256));
}

#[test]
fn validate_pitch_rejects_short_rows() {
    assert!(validate_pitch((64, 64), 64 * 4 - 4).is_err());
    assert_eq!(validate_pitch((64, 64), 64 * 4).unwrap(), 256);
    assert_eq!(validate_pitch((64, 64), 512).unwrap(), 512);
}
