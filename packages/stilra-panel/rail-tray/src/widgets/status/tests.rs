use super::{CELL, CLOCK_BOTTOM, CLOCK_HEIGHT, MIN_TRAY_TOP, PITCH, SLOTS};
use crate::widgets::{Kind, Plan, Rail};
use panel_session::{Desktop, Indicator, Status};
use stilra_desktop_entries::AppGroup;
use stilra_raster::IconKind;
use stilra_tray::ItemId;
use stilra_ui::Rect;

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
        .filter(|widget| !widget.invisible())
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
fn status_over_capacity_hides_tray_until_space_returns() {
    let desktop = Desktop::default();
    let status = status_with(5);
    // Only four grid slots fit above the reserved dock area; status takes priority.
    let mut rail = Rail::new(260, Plan::default(), &desktop, &status);
    set_tray(&mut rail, 3);
    rail.layout_indicators();

    let tray_start = rail.tray_start();
    let chevron = rail.widgets.len() - 2;
    let rects = visible_status_rects(&rail);
    assert_eq!(rects.len(), 5);
    assert_eq!(rail.tray_top, 80);
    assert_eq!(tray_rects(&rail, 3), vec![Rect::default(); 3]);
    assert!(
        rail.widgets[tray_start..tray_start + 3]
            .iter()
            .all(|widget| widget.invisible())
    );

    for (offset, rect) in rects.iter().enumerate() {
        let expected = Rect::new(
            10 + (offset % 2) as i32 * PITCH,
            80 + (offset / 2) as i32 * PITCH,
            CELL,
            CELL,
        );
        assert_eq!(*rect, expected);
        let (x, y) = rect.center();
        assert_eq!(rail.hit(x, y), Some(chevron - 5 + offset));
    }

    assert_eq!(rail.widgets[chevron].rect, Rect::new(24, 164, CELL, CELL));
    assert_eq!(rail.widgets[chevron + 1].rect, Rect::new(8, 200, 56, 48));

    // Two fewer status icons free one tray slot, sharing its row with a status cell.
    let damage = rail
        .update_status(status_with(3).indicators(), (None, None), |_| {})
        .expect("capacity change damages both layouts");
    assert!(damage.contains(22, 92) && damage.contains(22, 120));
    assert_eq!(rail.tray_top, 108);
    assert_eq!(
        rail.widgets[tray_start].rect,
        Rect::new(10, 108, CELL, CELL)
    );
    assert_eq!(
        rail.widgets[chevron - 3].rect,
        Rect::new(38, 108, CELL, CELL)
    );
    assert_eq!(rail.hit(22, 120), Some(tray_start));
    assert_eq!(rail.hit(50, 120), Some(chevron - 3));
    assert_eq!(rail.hit(35, 120), None);
    assert_eq!(tray_rects(&rail, 3)[1..], [Rect::default(); 2]);
}

#[test]
fn short_rail_overflows_dock_above_unified_grid() {
    let desktop = Desktop::default();
    let status = status_with(6);
    let plan = Plan {
        numbers: vec![1, 2, 3],
        apps: vec![
            AppGroup {
                key: "a1".into(),
                name: "App 1".into(),
                ids: vec![],
                bookmarked: false,
                installed: true,
                missing: None,
            },
            AppGroup {
                key: "a2".into(),
                name: "App 2".into(),
                ids: vec![],
                bookmarked: false,
                installed: true,
                missing: None,
            },
        ],
        ..Plan::default()
    };

    let mut rail = Rail::new(410, plan, &desktop, &status);
    let dock_start = rail.dock_start();
    let first = rail.widgets[dock_start].rect.center();
    let second = rail.widgets[dock_start + 1].rect.center();

    assert_eq!(rail.hit(first.0, first.1), Some(dock_start));
    assert_eq!(rail.hit(second.0, second.1), Some(dock_start + 1));

    set_tray(&mut rail, 6);
    rail.layout_indicators();
    assert_eq!(rail.tray_top, 146);
    assert!(rail.widgets[dock_start].overflow);
    assert!(rail.widgets[dock_start + 1].overflow);
    assert_ne!(rail.hit(first.0, first.1), Some(dock_start));
    assert_ne!(rail.hit(second.0, second.1), Some(dock_start + 1));

    set_tray(&mut rail, 0);
    rail.layout_indicators();
    assert_eq!(rail.hit(first.0, first.1), Some(dock_start));
    assert_eq!(rail.hit(second.0, second.1), Some(dock_start + 1));
}

#[test]
fn short_rail_separates_workspace_and_status_hits() {
    let plan = Plan {
        numbers: (1..=10).collect(),
        ..Default::default()
    };
    let rail = Rail::new(480, plan, &Desktop::default(), &status_with(5));
    assert_eq!(rail.hit(36, 256), Some(8));
    assert!(rail.widgets[..10].iter().all(|widget| !widget.invisible()));
    for (index, widget) in rail
        .widgets
        .iter()
        .enumerate()
        .filter(|(_, w)| !w.invisible())
    {
        assert!(
            !rail.widgets[..index]
                .iter()
                .any(|other| !other.invisible() && other.rect.intersects(widget.rect))
        );
    }

    assert_eq!(
        rail.widgets
            .iter()
            .filter(|w| !w.invisible() && w.rect.contains(36, 256))
            .count(),
        1
    );
}
