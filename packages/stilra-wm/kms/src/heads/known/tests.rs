use super::*;

fn edid(product: u16, serial: Option<u32>) -> Option<EdidIdentity> {
    Some(EdidIdentity {
        manufacturer: Some("ACM".into()),
        product: Some(product),
        serial,
        serial_text: None,
    })
}

fn seen(connector: &str, edid: Option<EdidIdentity>) -> Seen {
    Seen {
        connector: connector.into(),
        edid,
    }
}

#[test]
fn a_monitor_with_a_serial_is_recognised_on_any_connector() {
    let mut monitors = Monitors::default();
    let laptop = seen("eDP-1", edid(1, None));
    let desk = seen("DP-3", edid(2, Some(7)));

    assert_eq!(monitors.numbers(&[laptop.clone(), desk]), [1, 2]);
    assert_eq!(monitors.numbers(std::slice::from_ref(&laptop)), [1]);

    let docked = seen("DP-9", edid(2, Some(7)));
    assert_eq!(monitors.numbers(&[docked, laptop]), [2, 1]);
}

#[test]
fn twins_without_serials_are_told_apart_by_connector() {
    let mut monitors = Monitors::default();
    let left = seen("DP-1", edid(1, Some(0)));
    let right = seen("DP-2", edid(1, Some(0)));

    assert_eq!(monitors.numbers(&[left.clone(), right.clone()]), [1, 2]);
    assert_eq!(monitors.numbers(std::slice::from_ref(&right)), [2]);
    assert_eq!(monitors.numbers(&[right, left]), [2, 1]);
}

#[test]
fn twins_that_a_dock_renames_keep_their_order() {
    let mut monitors = Monitors::default();
    let pair = |a, b| [seen(a, edid(1, None)), seen(b, edid(1, None))];

    assert_eq!(monitors.numbers(&pair("DP-5", "DP-6")), [1, 2]);
    assert_eq!(monitors.numbers(&[]), []);
    assert_eq!(monitors.numbers(&pair("DP-7", "DP-8")), [1, 2]);
    // The names they have now count from here on.
    assert_eq!(monitors.numbers(&pair("DP-8", "DP-7")), [2, 1]);
}

#[test]
fn twins_with_the_same_serial_stay_two_monitors() {
    let mut monitors = Monitors::default();
    let left = seen("DP-1", edid(1, Some(0x0101_0101)));
    let right = seen("DP-2", edid(1, Some(0x0101_0101)));
    assert_eq!(monitors.numbers(&[left, right]), [1, 2]);
}

#[test]
fn another_monitor_on_the_same_connector_is_a_new_one() {
    let mut monitors = Monitors::default();
    assert_eq!(monitors.numbers(&[seen("DP-1", edid(1, Some(1)))]), [1]);
    assert_eq!(monitors.numbers(&[seen("DP-1", edid(2, Some(2)))]), [2]);
    assert_eq!(monitors.numbers(&[seen("DP-1", edid(1, Some(1)))]), [1]);
}

#[test]
fn an_unreadable_edid_falls_back_to_the_connector() {
    let mut monitors = Monitors::default();
    assert_eq!(monitors.numbers(&[seen("DP-1", edid(1, Some(1)))]), [1]);
    assert_eq!(monitors.numbers(&[seen("DP-1", None)]), [1]);
    assert_eq!(monitors.numbers(&[seen("DP-2", None)]), [2]);
    assert_eq!(monitors.numbers(&[seen("HDMI-A-1", edid(1, Some(1)))]), [1]);
}

#[test]
fn numbers_stay_below_the_mask_width_and_present_monitors_keep_theirs() {
    let mut monitors = Monitors::default();
    let fixed = seen("eDP-1", edid(1, Some(1)));

    for serial in 2..200 {
        let guest = seen("DP-1", edid(2, Some(serial)));
        let numbers = monitors.numbers(&[fixed.clone(), guest]);
        assert_eq!(numbers[0], 1);
        assert!(numbers[1] <= MAX_KNOWN as u32);
    }
}

#[test]
fn remembers_a_recently_returned_monitor_over_the_longest_absent_one() {
    let mut monitors = Monitors::default();
    let monitor = |serial| seen("DP-1", edid(2, Some(serial)));
    for serial in 1..=MAX_KNOWN as u32 {
        assert_eq!(monitors.numbers(&[monitor(serial)]), [serial]);
    }

    assert_eq!(monitors.numbers(&[monitor(1)]), [1]);
    assert_eq!(monitors.numbers(&[]), []);
    assert_eq!(monitors.numbers(&[monitor(33)]), [2]);
    assert_eq!(monitors.numbers(&[monitor(1), monitor(33)]), [1, 2]);
}
