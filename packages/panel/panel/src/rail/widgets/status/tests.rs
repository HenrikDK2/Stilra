use super::*;
use crate::desktop::Desktop;
use crate::providers::{Indicator, Status};
use crate::widgets::{Kind, Plan, Rail};
use stilra_desktop::AppGroup;
use stilra_raster::IconKind;
use stilra_tray::ItemId;

struct TestStatus {
    indicators: [Option<Indicator>; 10],
}

impl Status for TestStatus {
    fn indicators(&self) -> [Option<Indicator>; 10] {
        self.indicators
    }
}

fn indicator(icon: IconKind) -> Option<Indicator> {
    Some(Indicator {
        icon,
        available: true,
        badge: None,
        percent: None,
    })
}

fn status_with(count: usize) -> TestStatus {
    let mut indicators = [None; 10];
    let icons = [
        IconKind::Wifi(3),
        IconKind::Vpn,
        IconKind::Bluetooth,
        IconKind::VolumeHigh,
        IconKind::Brightness,
        IconKind::Bell,
        IconKind::Play,
        IconKind::EthernetOff,
        IconKind::Battery {
            level: 80,
            charging: false,
        },
    ];

    for slot in 0..count.min(icons.len()) {
        indicators[slot] = indicator(icons[slot]);
    }
    indicators[9] = indicator(IconKind::ChevronRight);

    TestStatus { indicators }
}

fn set_tray(rail: &mut Rail, count: usize) {
    let start = rail.tray_start();

    for offset in 0..crate::tray::SLOTS {
        rail.widgets[start + offset].kind = if offset < count {
            Kind::Tray((offset + 1) as ItemId)
        } else {
            Kind::Hidden
        };
    }
}

fn visible_status_rects(rail: &Rail) -> Vec<Rect> {
    let chevron = rail.widgets.len() - 2;
    let status_start = chevron + 1 - SLOTS;

    rail.widgets[status_start..chevron]
        .iter()
        .filter(|widget| !widget.kind.invisible())
        .map(|widget| widget.rect)
        .collect()
}

fn tray_rects(rail: &Rail, count: usize) -> Vec<Rect> {
    let start = rail.tray_start();

    rail.widgets[start..start + count]
        .iter()
        .map(|widget| widget.rect)
        .collect()
}

#[test]
fn single_column_places_status_centered_above_chevron() {
    let desktop = Desktop::default();
    let status = status_with(5);
    let rail = Rail::new(800, Plan::default(), &desktop, &status);
    let chevron = rail.widgets.len() - 2;
    let chevron_top = 800 - CLOCK_BOTTOM - CLOCK_HEIGHT - 12 - CELL;
    let expected_top = chevron_top - 5 * PITCH;

    assert!(!rail.compact);
    assert_eq!(rail.tray_top, expected_top);
    assert_eq!(
        rail.widgets[chevron].rect,
        Rect::new(24, chevron_top, CELL, CELL)
    );

    let rects = visible_status_rects(&rail);
    assert_eq!(rects.len(), 5);
    for (row, rect) in rects.iter().enumerate() {
        assert_eq!(
            *rect,
            Rect::new(24, expected_top + row as i32 * PITCH, CELL, CELL)
        );
    }
}

#[test]
fn unified_two_column_grid_avoids_orphans_and_aligns_columns() {
    let desktop = Desktop::default();
    let status = status_with(5);
    let mut rail = Rail::new(800, Plan::default(), &desktop, &status);
    let chevron_top = 800 - CLOCK_BOTTOM - CLOCK_HEIGHT - 12 - CELL;

    // 1 tray + 5 status = 6 items -> 3 rows, 0 orphans.
    set_tray(&mut rail, 1);
    rail.layout_indicators();

    let expected_top = chevron_top - 3 * PITCH;
    assert!(rail.compact);
    assert_eq!(rail.tray_top, expected_top);
    assert_eq!(
        tray_rects(&rail, 1),
        vec![Rect::new(10, expected_top, CELL, CELL)]
    );
    assert_eq!(
        visible_status_rects(&rail),
        vec![
            Rect::new(38, expected_top, CELL, CELL),
            Rect::new(10, expected_top + PITCH, CELL, CELL),
            Rect::new(38, expected_top + PITCH, CELL, CELL),
            Rect::new(10, expected_top + 2 * PITCH, CELL, CELL),
            Rect::new(38, expected_top + 2 * PITCH, CELL, CELL),
        ]
    );

    // 2 tray + 5 status = 7 items -> 4 rows; odd final item stays in left column (x = 10).
    set_tray(&mut rail, 2);
    rail.layout_indicators();

    let expected_top = chevron_top - 4 * PITCH;
    assert!(rail.compact);
    assert_eq!(rail.tray_top, expected_top);
    assert_eq!(
        tray_rects(&rail, 2),
        vec![
            Rect::new(10, expected_top, CELL, CELL),
            Rect::new(38, expected_top, CELL, CELL),
        ]
    );
    let status_rects = visible_status_rects(&rail);
    assert_eq!(status_rects.len(), 5);
    assert_eq!(
        status_rects[0],
        Rect::new(10, expected_top + PITCH, CELL, CELL)
    );
    assert_eq!(
        status_rects[4],
        Rect::new(10, expected_top + 3 * PITCH, CELL, CELL)
    );
}

#[test]
fn overflow_uses_full_unified_capacity_and_preserves_status() {
    let desktop = Desktop::default();
    let status = status_with(5);
    // h = 300 -> clock_top = 240, chevron_top = 204, room = 104 -> 3 rows * 2 cols = 6 slots.
    let mut rail = Rail::new(300, Plan::default(), &desktop, &status);

    // 3 tray + 5 status = 8 items > 6 slots -> 1 tray visible (no wasted slot), 2 dropped.
    set_tray(&mut rail, 3);
    rail.layout_indicators();

    let chevron_top = 300 - CLOCK_BOTTOM - CLOCK_HEIGHT - 12 - CELL;
    let expected_top = chevron_top - 3 * PITCH;
    assert!(rail.compact);
    assert_eq!(rail.tray_top, expected_top);
    assert!(rail.tray_top >= MIN_TRAY_TOP);

    let trays = tray_rects(&rail, 3);
    assert_eq!(trays[0], Rect::new(10, expected_top, CELL, CELL));
    assert_eq!(trays[1], Rect::default());
    assert_eq!(trays[2], Rect::default());

    let statuses = visible_status_rects(&rail);
    assert_eq!(statuses.len(), 5);
    assert_eq!(statuses[0], Rect::new(38, expected_top, CELL, CELL));
    assert_eq!(
        statuses[4],
        Rect::new(38, expected_top + 2 * PITCH, CELL, CELL)
    );
}

#[test]
fn short_rail_overflows_dock_above_unified_grid() {
    let desktop = Desktop::default();
    let status = status_with(5);
    let plan = Plan {
        numbers: vec![1, 2, 3],
        apps: vec![
            AppGroup {
                key: "a1".into(),
                name: "App 1".into(),
                ids: vec![],
                bookmarked: false,
                installed: true,
            },
            AppGroup {
                key: "a2".into(),
                name: "App 2".into(),
                ids: vec![],
                bookmarked: false,
                installed: true,
            },
        ],
    };
    let rail = Rail::new(300, plan, &desktop, &status);
    let dock_start = rail.dock_start();

    assert!(rail.widgets[dock_start].overflow);
    assert!(rail.widgets[dock_start + 1].overflow);
}
