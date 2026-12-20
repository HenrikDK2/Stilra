use super::*;
use stilra_ui::Rect;

const SURFACE: Rect = Rect::new(0, 0, 499, 1252);
const OPEN: Rect = Rect::new(80, 450, 416, 342);
const CLOSING: Rect = Rect::new(80, 520, 416, 200);

fn configured() -> Screen {
    let mut screen = Screen::default();
    screen.set_logical_size(SURFACE.width as u32, SURFACE.height as u32);
    screen.dirty = vec![false; 2];
    screen.glass = OPEN;
    screen
}

#[test]
fn glass_and_rail_tint_keep_the_old_shadow_without_full_damage() {
    let mut screen = configured();
    screen.dirty[1] = true;
    let patch = screen.sync_glass(CLOSING);
    assert!(screen.dirty[0], "the frost region needs a full paint");
    let scale = Scale::from_units(138);
    let bounds = patch.unwrap_or(SURFACE).scaled(scale);
    let bytes = bounds.width * bounds.height * 4;
    eprintln!("drawer shadow damage: {bytes} B");
    assert_eq!(patch, Some(OPEN.inset(-crate::drawer::POPOVER_SHADOW)));
    assert!(bytes < 1_000_000);
}

#[test]
fn glass_keeps_true_full_invalidation_and_clips_at_the_surface_edges() {
    let mut screen = configured();
    screen.dirty[0] = true;
    assert_eq!(screen.sync_glass(CLOSING), None);
    screen.dirty.fill(false);
    assert_eq!(screen.sync_glass(CLOSING), None);
    assert!(!screen.dirty[0]);
    assert_eq!(screen.sync_glass(SURFACE), Some(SURFACE));
}
