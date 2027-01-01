use super::super::ownership::tests::connect;
use super::*;
use crate::{config::Config, keymap::Mods};

#[test]
fn adopt_clears_stale_column_before_cross_monitor_retile() {
    let config = Config::parse(
        r#"
        layout three {
            columns = 33% 33% 34%
        }
        layout one {
            columns = 100%
        }
        "#,
        Mods::default(),
    )
    .expect("valid layout config");

    let left = Rect::new(0, 0, 1920, 1080);
    let right = Rect::new(1920, 0, 1920, 1080);
    let mut model = Desktop::new(config.layouts, 1920, 1080);
    connect(&mut model, &[left, right]);

    // Switch monitor 1 to the 1-column layout while monitor 0 keeps the 3-column layout.
    model.focus_monitor(1);
    model.cycle_layout(true);
    model.focus_monitor(0);

    model.insert_with_geometry(1, None, None);
    model.insert_with_geometry(2, None, None);
    model.insert_with_geometry(3, None, None);

    // Float window 3 and drop it into column 2 on monitor 0 so window.column == Some(2).
    let float_rect = Rect::new(100, 100, 400, 300);
    assert!(model.set_float(3, true, float_rect));
    let drop_target = model
        .tile_drop_at(0, 1700, None)
        .expect("drop target in third column");
    assert!(model.tile_drop(3, drop_target));
    assert_eq!(
        model.spaces[0]
            .windows
            .iter()
            .find(|w| w.id == 3)
            .unwrap()
            .column,
        Some(2)
    );

    // Float window 3 again, adopt it onto monitor 1 (1-column layout), and re-tile it.
    assert!(model.set_float(3, true, Rect::new(2100, 100, 400, 300)));
    model.adopt(3, 1);

    // Without clearing window.column in Desktop::adopt, re-tiling on monitor 1 panics OOB in Zones::rebuild.
    assert!(model.set_float(3, false, Rect::new(2100, 100, 400, 300)));
    assert_eq!(
        model.spaces[1]
            .windows
            .iter()
            .find(|w| w.id == 3)
            .unwrap()
            .column,
        None
    );
    let rect = model.rect(3).expect("adopted window has a tiled rect");
    assert!(rect.x >= right.x && rect.x + rect.w <= right.x + right.w);
    assert!(rect.w > 0 && rect.h > 0);
}
