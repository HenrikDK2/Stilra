use super::fatal_error;

#[test]
fn client_provoked_errors_do_not_reset_xwayland() {
    // BadWindow, BadMatch, BadAtom, BadValue from forged events.
    for code in [3, 8, 5, 2, 9, 15] {
        assert!(!fatal_error(false, code));
    }

    assert!(fatal_error(true, 5));
    assert!(fatal_error(false, 10));
}
