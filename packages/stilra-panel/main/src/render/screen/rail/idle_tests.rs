use super::*;
use crate::dashboard::drawer::{self, View};
use crate::dashboard::popup::Control;
use crate::render::paint::RAIL_WIDTH;

const SECTION_WIDTH: i32 = drawer::SECTION_SURFACE + drawer::POPOVER_SHADOW;

fn configure(screen: &mut Screen, width: i32) {
    let height = 1252;
    screen.set_logical_size(width as u32, height);
    let rows = screen.scale.physical(height as i32) as usize;
    screen.resize_rail_pixels(screen.scale.physical(width) as usize * rows);
}

fn open_section(scale: Scale) -> Screen {
    let mut screen = Screen::default();
    screen.set_scale(scale);
    screen.set_drawer(Some(View::Section(Control::Bluetooth)));
    configure(&mut screen, SECTION_WIDTH);
    screen.pixels.fill(0x80a1b2c3);
    screen
}

#[test]
fn rail_configure_after_focus_loss_releases_section_pixels_and_masks() {
    let mut screen = open_section(Scale::from_units(138));
    let width = screen.scale.physical(drawer::CONTENT_WIDTH);
    for height in 250..314 {
        screen.shapes.rounded(width, height, 12, 0);
    }

    // Focus was lost before the next screen sync, so it sees no open drawer.
    screen.lose_keyboard();
    assert!(screen.drawer.is_none());
    let before = screen.pixels.capacity() * size_of::<u32>();
    let masks = screen.shapes.mask_bytes();
    configure(&mut screen, RAIL_WIDTH);
    let after = screen.pixels.capacity() * size_of::<u32>();
    let retained = screen.shapes.mask_bytes();
    eprintln!(
        "section to rail: pixel capacity {before} -> {after} B, masks {masks} -> {retained} B"
    );
    assert_eq!(before, 542 * 1440 * 4);
    assert!(masks > 0);
    assert_eq!(after, 83 * 1440 * 4);
    assert_eq!(retained, 0);
    assert!(screen.pixels.iter().all(|pixel| *pixel == 0x80a1b2c3));
}

#[test]
fn rail_configure_after_animated_close_observes_the_new_buffer_length() {
    let mut screen = open_section(Scale::ONE);
    screen.close_drawer();
    assert!(screen.section_closing);
    screen.finish_drawer();
    // The animation's last frame still had the section's geometry.
    screen.trim_idle_caches();
    assert_eq!(screen.pixels.len(), SECTION_WIDTH as usize * 1252);
    configure(&mut screen, RAIL_WIDTH);
    assert_eq!(screen.pixels.capacity(), RAIL_WIDTH as usize * 1252);

    // A repeated rail configuration must leave the warm rail cache alone.
    screen.shapes.rounded(48, 48, 12, 0);
    configure(&mut screen, RAIL_WIDTH);
    assert!(screen.shapes.mask_bytes() > 0);
}

#[test]
fn stale_rail_configure_during_reopen_keeps_the_section_allocation() {
    let mut screen = open_section(Scale::from_units(180));
    screen.shapes.rounded(150, 100, 12, 0);
    let pixels = screen.pixels.as_ptr();
    let capacity = screen.pixels.capacity();
    screen.lose_keyboard();
    screen.set_drawer(Some(View::Section(Control::Bluetooth)));
    configure(&mut screen, RAIL_WIDTH);
    assert_eq!(screen.pixels.capacity(), capacity);
    assert!(screen.shapes.mask_bytes() > 0);
    configure(&mut screen, SECTION_WIDTH);
    assert_eq!(screen.pixels.as_ptr(), pixels);
    assert_eq!(screen.pixels.len(), capacity);
}

#[test]
fn idle_rail_releases_drawer_capacity_without_losing_painted_pixels() {
    let mut screen = Screen::default();
    let height = 1440;
    let rail = 83 * height;
    let drawer = 574 * height;
    screen.pixels.resize(drawer, 0x80a1b2c3);
    screen.pixels.truncate(rail);
    screen.drawer = Some(crate::dashboard::drawer::View::Dashboard);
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

    screen.drawer = Some(crate::dashboard::drawer::View::Dashboard);
    screen.trim_idle_caches();
    assert!(screen.shapes.mask_bytes() > 0);
    assert_eq!(screen.popup_shapes.mask_bytes(), 0);

    screen.popup_shapes.rounded(200, 120, 12, 0);
    screen.drawer = None;
    screen.trim_idle_caches();
    assert_eq!(screen.shapes.mask_bytes(), 0);
    assert_eq!(screen.popup_shapes.mask_bytes(), 0);
}

#[test]
fn leaving_the_bluetooth_section_ends_its_scan() {
    let stops = |screen: &mut Screen| {
        std::mem::take(&mut screen.commands)
            .iter()
            .filter(|command| {
                matches!(
                    command,
                    drawer::Command::Choose(crate::dashboard::details::Action::Discovery(false))
                )
            })
            .count()
    };
    for next in [
        None,
        Some(View::Dashboard),
        Some(View::Section(Control::Wifi)),
    ] {
        let mut screen = open_section(Scale::ONE);
        assert_eq!(stops(&mut screen), 0);
        screen.set_drawer(next);
        assert_eq!(stops(&mut screen), 1);
        screen.set_drawer(None);
        assert_eq!(stops(&mut screen), 0);
    }
}
