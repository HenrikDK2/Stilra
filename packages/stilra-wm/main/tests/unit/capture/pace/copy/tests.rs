use super::embedded_cursor;
use std::sync::Arc;
use stilra_protocols::server::share::wm_share_session_v1::State as Shown;
use stilra_sys::shared_mapping::SharedMapping;
use wm_capture::damage::FrameDamage;
use wm_capture::stream_cursor;
use wm_capture::stream_cursor::Mode;
use wm_capture::target::Target;
use wm_capture_model::stream::Placement;
use wm_capture_ops::cursor::{Draw, Placed};
use wm_core::layout::Rect;
use wm_input::cursor_theme::Image;

fn cursor_placed(x: i32, y: i32, size: u32) -> Placed {
    let image = Arc::new(Image {
        pixels: vec![0xff00_00ff; (size * size) as usize],
        width: size,
        height: size,
        hotspot: (0, 0),
    });
    Placed {
        image,
        generation: 1,
        sprite: Rect::new(x, y, size as i32, size as i32),
    }
}

#[stilra_unit::test]
fn embedded_cursor_in_smaller_pool_is_clipped_to_ring_bounds() {
    // Outgrown stream: placement.content is 20x20 while ring pool is only 8x8.
    let placement = Placement {
        source: Rect::new(0, 0, 20, 20),
        content: Rect::new(0, 0, 20, 20),
    };
    let bounds = Rect::new(0, 0, 8, 8);

    // Cursor entirely outside ring bounds (inside placement.content) produces None.
    let outside = cursor_placed(12, 12, 4);
    assert!(
        embedded_cursor(
            Mode::Embedded,
            Shown::Live,
            Some(placement),
            bounds,
            Some(&outside)
        )
        .is_none(),
        "cursor outside ring bounds must not be scheduled for embedded draw"
    );

    // Cursor straddling the ring edge (6, 6, 4x4) is clipped to (6, 6, 2x2).
    let edge = cursor_placed(6, 6, 4);
    let draw = embedded_cursor(
        Mode::Embedded,
        Shown::Live,
        Some(placement),
        bounds,
        Some(&edge),
    )
    .expect("partially visible cursor should still draw inside bounds");
    assert_eq!(draw.clipped, Rect::new(6, 6, 2, 2));

    // Even if draw_in_slot receives an unclipped Draw extending beyond the 8x8 target,
    // it clips to `bounds` and never writes out of the slot mapping.
    let stride = 8 * 4;
    let size = stride * 8;
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(size as u64).unwrap();
    let map = SharedMapping::read_write(&file, size).unwrap();
    let target = Target::mapped(map, stride);
    let damage = FrameDamage::full(bounds);
    let unclipped = Draw {
        placed: edge,
        clipped: Rect::new(6, 6, 4, 4),
    };
    stream_cursor::draw_in_slot(&target, bounds, &damage, &unclipped)
        .expect("draw_in_slot must clip to target bounds instead of writing OOB");
}
