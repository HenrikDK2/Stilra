use super::*;

#[test]
fn idle_rail_releases_drawer_capacity_without_losing_painted_pixels() {
    let mut screen = Screen::default();
    let height = 1440;
    let rail = 83 * height;
    let drawer = 574 * height;
    screen.pixels.resize(drawer, 0x80a1b2c3);
    screen.pixels.truncate(rail);
    screen.drawer = Some(crate::drawer::View::Dashboard);
    screen.trim_idle_caches();
    assert!(screen.pixels.capacity() >= drawer);

    screen.drawer = None;
    screen.trim_idle_caches();
    assert_eq!(screen.pixels.capacity(), rail);
    assert!(screen.pixels.iter().all(|pixel| *pixel == 0x80a1b2c3));

    screen.pixels.resize(drawer, 0);
    assert!(screen.pixels[rail..].iter().all(|pixel| *pixel == 0));
}

#[test]
fn idle_trim_clears_shape_masks_only_when_overlays_are_closed() {
    let mut screen = Screen::default();
    screen.shapes.rounded(120, 48, 12, 0);
    screen.popup_shapes.rounded(200, 120, 12, 0);
    assert!(screen.shapes.mask_bytes() > 0);
    assert!(screen.popup_shapes.mask_bytes() > 0);

    screen.drawer = Some(crate::drawer::View::Dashboard);
    screen.trim_idle_caches();
    assert!(screen.shapes.mask_bytes() > 0);
    assert_eq!(screen.popup_shapes.mask_bytes(), 0);

    screen.popup_shapes.rounded(200, 120, 12, 0);
    screen.drawer = None;
    screen.trim_idle_caches();
    assert_eq!(screen.shapes.mask_bytes(), 0);
    assert_eq!(screen.popup_shapes.mask_bytes(), 0);
}
