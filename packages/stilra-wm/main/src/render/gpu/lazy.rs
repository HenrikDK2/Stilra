//! Lives in `wm_capture_ops::lazy`; its tests need the whole compositor.
pub(crate) use wm_capture_ops::lazy::*;

#[cfg(feature = "unit-tests")]
mod tests {
    use super::oversized;

    #[stilra_unit::test]
    fn only_images_past_the_texture_limit_are_skipped() {
        let limit = stilra_sys_vulkan::vk::MAX_TEXTURE_EDGE as i32;

        assert!(!oversized(limit, limit));
        assert!(oversized(limit + 1, 1));
        assert!(oversized(1, limit + 1));
    }
}
