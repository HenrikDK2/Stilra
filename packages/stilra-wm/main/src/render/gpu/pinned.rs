//! In-place texture uploads live in `wm_gpu_paint::pinned`.
pub(crate) use wm_gpu_paint::pinned::{write, write_all};

#[cfg(feature = "unit-tests")]
mod tests {
    use wm_core::layout::Rect;
    use wm_gpu_paint::pinned::overrides;

    #[stilra_unit::test]
    fn only_overrides_inside_the_upload_block_a_packed_copy() {
        let color = Some([7, 19, 31, 127]);
        let rows = [color, None, None, color];
        let band = Rect::new(0, 1, 72, 2);
        assert!(overrides(&rows, band).is_empty());
        assert!(overrides(&[], band).is_empty());
        assert_eq!(overrides(&rows, Rect::new(1, 2, 4, 2)), rows);
        assert_eq!(overrides(&rows[..1], Rect::new(0, 0, 72, 4)), &rows[..1]);
    }
}
