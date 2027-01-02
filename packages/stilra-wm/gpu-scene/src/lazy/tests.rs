use super::oversized;

#[test]
fn only_images_past_the_texture_limit_are_skipped() {
    let limit = stilra_sys_vulkan_canvas::MAX_TEXTURE_EDGE as i32;

    assert!(!oversized(limit, limit));
    assert!(oversized(limit + 1, 1));
    assert!(oversized(1, limit + 1));
}
