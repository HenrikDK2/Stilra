use super::{FocusDelivery, note_event_time};
use stilra_x11::Event;

#[test]
fn tracks_nonzero_x_time_across_focus_changes() {
    let mut focus = FocusDelivery::default();
    assert_eq!(focus.time(), 0);
    focus.note_time(12345);
    assert_eq!(focus.time(), 12345);
    focus.note_time(0);
    assert_eq!(focus.time(), 12345);

    note_event_time(
        &mut focus,
        Event::Property {
            window: 1,
            atom: 2,
            time: 67890,
            deleted: false,
        },
    );
    assert_eq!(focus.time(), 67890);

    focus.change(Some(0x42));
    assert!(focus.hold(key(1, 100, 38, true)));
    assert_eq!(focus.keys.len(), 1);
    assert_eq!(focus.time(), 67890);

    focus.change(None);
    assert!(focus.keys.is_empty());
    assert!(!focus.hold(key(2, 101, 38, false)));
    assert_eq!(focus.time(), 67890);
}

#[test]
fn returning_to_same_window_invalidates_old_acknowledgement() {
    let mut focus = FocusDelivery::default();
    focus.change(Some(10));
    let old = focus.pending();
    focus.hold(key(1, 2, 30, true));
    focus.change(Some(11));
    focus.change(Some(10));

    assert_ne!(focus.pending(), old);
    assert!(focus.keys.is_empty());
}

#[test]
fn click_keeps_pending_keys_but_cannot_retry_after_focus_leaves() {
    let mut focus = FocusDelivery::default();
    focus.change(Some(10));
    let ticket = focus.pending();
    focus.hold(key(1, 2, 30, true));
    focus.clicked(10);
    assert_eq!(focus.pending(), ticket);
    assert_eq!(focus.keys.len(), 1);
    focus.change(None);
    assert!(!focus.clicked);
    assert!(focus.keys.is_empty());
}

#[test]
fn old_selection_timestamp_does_not_rewind_x_clock() {
    let mut focus = FocusDelivery::default();
    focus.note_time(u32::MAX - 2);
    focus.note_time(4);
    focus.note_time(u32::MAX - 1);
    assert_eq!(focus.time(), 4);

    note_event_time(
        &mut focus,
        Event::SelectionOwner {
            subtype: 0,
            window: 1,
            owner: 2,
            selection: 3,
            time: 12,
            selection_time: 5,
        },
    );
    assert_eq!(focus.time(), 12);
}

#[test]
fn unresponsive_focus_client_does_not_accumulate_unbounded_keys() {
    let mut focus = FocusDelivery::default();
    focus.change(Some(10));

    for serial in 0..=super::MAX_HELD_KEYS as u32 {
        assert!(focus.hold(key(serial, 1, 30, true)));
    }

    assert!(focus.keys.is_empty());
    assert!(focus.hold(key(1000, 1, 30, false)));
    assert!(focus.keys.is_empty());

    focus.change(Some(11));
    assert!(focus.hold(key(1001, 1, 30, true)));
    assert_eq!(focus.keys.len(), 1);
}

#[test]
fn click_after_overflow_and_acknowledgment_can_hold_new_keys() {
    let mut focus = FocusDelivery::default();
    focus.change(Some(10));
    focus.clicked(10);
    for serial in 0..=super::MAX_HELD_KEYS as u32 {
        assert!(focus.hold(key(serial, 1, 30, true)));
    }
    let ticket = focus.pending();
    focus.finish();
    focus.clicked(10);
    assert_eq!(focus.pending(), ticket);
    assert!(focus.hold(key(1002, 1, 30, true)));
    assert_eq!(focus.keys.len(), 1);
}

#[test]
fn dirty_focus_model_matches_active_window_and_clears() {
    let mut focus = FocusDelivery::default();
    focus.mark_dirty(0x10);
    focus.mark_dirty(0x10);
    assert_eq!(focus.dirty_windows, [0x10]);
    assert!(!focus.take_dirty(0x20));
    assert!(focus.dirty_windows.is_empty());

    focus.mark_dirty(0x30);
    assert!(!focus.take_dirty(0));
    focus.mark_dirty(0x30);
    assert!(focus.take_dirty(0x30));
    assert!(focus.dirty_windows.is_empty());
}

fn key(serial: u32, time: u32, key: u32, down: bool) -> super::SeatKey {
    super::SeatKey {
        serial,
        time,
        key,
        down,
        before: [0; 4],
        mods: [0; 4],
        forwarded: false,
    }
}
