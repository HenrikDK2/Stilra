use super::{MAX_REPLIES, MAX_WINDOWS, Window, fatal_error, insert_window, within_reply_cap};
use std::collections::HashMap;

#[test]
fn client_provoked_errors_do_not_reset_xwayland() {
    // BadWindow, BadMatch, BadAtom, BadValue from forged events.
    for code in [3, 8, 5, 2, 9, 15] {
        assert!(!fatal_error(false, code));
    }

    assert!(fatal_error(true, 5));
    assert!(fatal_error(false, 10));
}

#[test]
fn window_and_reply_caps_reject_cap_plus_one() {
    let mut windows: HashMap<u32, Window> = HashMap::new();
    for id in 0..MAX_WINDOWS as u32 {
        assert!(insert_window(&mut windows, id).is_some());
    }
    assert_eq!(windows.len(), MAX_WINDOWS);
    // Existing window stays mutable; new cap + 1 window is rejected.
    assert!(insert_window(&mut windows, 0).is_some());
    assert!(insert_window(&mut windows, MAX_WINDOWS as u32).is_none());
    assert_eq!(windows.len(), MAX_WINDOWS);

    assert!(within_reply_cap(MAX_REPLIES - 1));
    assert!(!within_reply_cap(MAX_REPLIES));
}
