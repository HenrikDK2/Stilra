use wm_capture_proto::image_copy_capture::frame_dispatch::clip_buffer_damage;
use wm_core::layout::Rect;

#[stilra_unit::test]
fn damage_buffer_clips_in_buffer_local_space_then_translates_by_crop_origin() {
    let crop = Rect::new(1920, 100, 800, 600);

    // Buffer-local rect inside secondary monitor crop translates to canvas coordinates.
    assert_eq!(
        clip_buffer_damage(crop, 10, 20, 50, 40),
        Rect::new(1930, 120, 50, 40)
    );

    // Oversized buffer-local rect clips to buffer dimensions without overflowing i32.
    assert_eq!(
        clip_buffer_damage(crop, 790, 590, i32::MAX, i32::MAX),
        Rect::new(2710, 690, 10, 10)
    );

    // Buffer-local rect entirely outside buffer dimensions yields empty damage.
    assert!(clip_buffer_damage(crop, 800, 0, 50, 50).is_empty());
}
