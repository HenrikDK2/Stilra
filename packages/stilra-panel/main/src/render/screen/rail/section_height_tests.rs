//! The standalone detail section animates its height when its content changes.

use super::*;
use crate::dashboard::details::{Kind, Row};
use crate::dashboard::drawer::{Card, View, slot_of};
use crate::{config::DockMotion, dashboard::popup::Control};

fn item(index: usize) -> Row {
    Row {
        label: format!("device {index}"),
        action: None,
        active: false,
        kind: Kind::Item,
        icon: None,
        secured: false,
        quiet: false,
        note: "".into(),
    }
}

fn section(rows: usize) -> Screen {
    let control = Control::Bluetooth;
    let mut screen = Screen {
        logical: (420, 900),
        drawer: Some(View::Section(control)),
        detail: Some(Detail::Status(control)),
        ..Default::default()
    };
    screen.options.control = Some(control);
    screen.options.rows = (0..rows).map(item).collect();
    screen.sync_card(DockMotion::Animate);
    screen
}

fn glass(screen: &Screen) -> i32 {
    screen.full_drawer_layout().glass.height
}

fn settle(screen: &mut Screen) {
    let later = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let wanted = screen.wanted_card();

    screen.expand.step(wanted, later, true);
}

#[test]
fn section_opens_full_then_shrinks_and_grows_smoothly() {
    let mut screen = section(5);
    let full = glass(&screen);
    assert_eq!(screen.expand.slot, slot_of(Control::Bluetooth));
    assert!(!screen.expand.moving(), "opening snaps to the full card");

    screen.options.rows.truncate(1);
    assert!(Card::height(&screen.options) < full);
    assert!(screen.sync_card(DockMotion::Animate), "shrink animates");
    assert_eq!(glass(&screen), full, "the first frame keeps the old height");
    settle(&mut screen);
    let small = glass(&screen);
    assert!(small < full);

    screen.options.rows = (0..5).map(item).collect();
    assert!(screen.sync_card(DockMotion::Animate), "growth animates");
    assert_eq!(
        glass(&screen),
        small,
        "the first frame keeps the old height"
    );
    settle(&mut screen);
    assert_eq!(glass(&screen), full);
}

#[test]
fn disabled_motion_snaps_card_changes() {
    let mut screen = section(5);
    screen.options.rows.truncate(1);
    assert!(!screen.sync_card(DockMotion::Immediate));
    assert_eq!(screen.expand.height, Card::height(&screen.options));
}
#[test]
fn settling_slide_damages_once() {
    let mut screen = section(2);
    screen.dirty = vec![false];
    screen.options.slide = crate::dashboard::details::slide::Slide::between(
        &[(1, 0)],
        &[(1, 40)],
        std::time::Instant::now(),
    );
    assert!(!screen.sync_card(DockMotion::Immediate));
    assert!(std::mem::take(&mut screen.dirty[0]));
    assert!(!screen.sync_card(DockMotion::Immediate));
    assert!(!screen.dirty[0]);
}
