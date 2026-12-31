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
    assert_eq!(
        patch,
        Some(OPEN.inset(-panel_render::drawer::POPOVER_SHADOW))
    );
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

#[test]
fn glass_and_other_changes_publish_every_pixel_at_fractional_scales() {
    use stilra_ui::{Damage, damage::pixel_rows};
    use stilra_wlclient::SurfaceDamage;

    let mut screen = configured();
    screen.dirty[1] = true;
    screen.reflow =
        panel_render::screen::reflow::repaint(SURFACE.width, SURFACE.height, Scale::ONE);
    screen.reflow.clear();
    let hover = Rect::new(0, 80, 72, 42);
    let exposed = Rect::new(0, 960, 72, 85);
    let glow = Rect::new(6, 276, 60, 60);
    let moved = Rect::new(0, 892, 72, 70);
    screen.reflow.expose(exposed);
    let glass = screen.sync_glass(CLOSING);
    let clips = std::iter::once(hover)
        .chain(screen.reflow.clips())
        .chain([glow]);
    let mut changed = Damage::default();
    changed.add(moved);
    let mut paints = Vec::new();
    damage::repaint(&mut changed, Some(SURFACE), glass, clips, |rect| {
        paints.push(rect)
    });
    assert_eq!(paints, [SURFACE]);
    for scale in [
        Scale::ONE,
        Scale::from_units(138),
        Scale::from_units(150),
        Scale::from_units(180),
        Scale::from_integer(2),
    ] {
        let surface = SURFACE.scaled(scale);
        let stride = surface.width as usize;
        let mut expected = vec![0u32; stride * surface.height as usize];
        for rect in [
            OPEN.inset(-panel_render::drawer::POPOVER_SHADOW),
            hover,
            exposed,
            glow,
            moved,
        ] {
            for row in pixel_rows(rect, scale, stride) {
                expected[row].fill(1);
            }
        }
        let mut actual = vec![0; expected.len()];
        let mut pixels = 0;
        for &rect in changed.rects() {
            let SurfaceDamage::Buffer {
                x,
                y,
                width,
                height,
            } = stilra_app::buffer_damage(rect, scale)
            else {
                panic!("expected physical damage");
            };
            for row in pixel_rows(Rect::new(x, y, width, height), Scale::ONE, stride) {
                pixels += row.len();
                actual[row.clone()].copy_from_slice(&expected[row]);
            }
        }
        assert!(expected == actual);
        assert!(pixels < expected.len() / 3);
        eprintln!(
            "{}x{} mixed damage {} of {} B",
            surface.width,
            surface.height,
            pixels * 4,
            expected.len() * 4
        );
    }
}

#[test]
fn glass_damage_does_not_change_ordinary_paint_clips() {
    let mut changed = stilra_ui::Damage::default();
    let mut paints = Vec::new();
    damage::repaint(&mut changed, None, None, [OPEN].into_iter(), |rect| {
        paints.push(rect)
    });
    assert_eq!(paints, [OPEN]);
    assert_eq!(changed.rects(), [OPEN]);

    paints.clear();
    damage::repaint(
        &mut changed,
        Some(SURFACE),
        None,
        [OPEN].into_iter(),
        |rect| paints.push(rect),
    );
    assert_eq!(paints, [SURFACE]);
    assert_eq!(changed.rects(), [SURFACE]);
}

#[test]
fn clock_change_reaches_rail_before_icon_reset() {
    let mut screen = super::test_screen();
    let index = screen.rail.as_ref().unwrap().widgets.len();
    let old = panel_session::config::load(None);
    let mut next = panel_session::config::load(None);
    next.clock12 = !old.clock12;
    next.icon_theme = "other".into();
    screen.reload(&next, &old);
    assert!(screen.dirty[index]);
}
