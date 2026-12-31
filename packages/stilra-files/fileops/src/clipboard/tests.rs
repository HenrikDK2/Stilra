#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn paste(clipboard: &Clipboard, token: Option<CutToken>) -> bool {
    let value = Selection {
        paths: vec!["/source".into()],
        cut: true,
        token,
    };
    clipboard
        .run(Request::PasteExternal("/dest".into(), value))
        .unwrap()
        .paste
        .is_some()
}

fn cut(clipboard: &Clipboard) -> CutToken {
    let token = clipboard.new_cut().unwrap();
    let value = Selection {
        paths: vec!["/source".into()],
        cut: true,
        token: Some(token),
    };
    clipboard.run(Request::Set(value)).unwrap();
    CutToken::parse(&token.mime()).unwrap()
}

#[test]
fn another_window_can_consume_a_shared_cut_only_once() {
    let first = Clipboard::open().unwrap();
    let second = first.clone();
    let token = cut(&first);
    assert!(paste(&second, Some(token)));
    assert!(!paste(&second, Some(token)));
    assert!(!paste(&first, Some(token)));
}

#[test]
fn previous_offer_cannot_consume_a_new_cut_at_the_same_path() {
    let first = Clipboard::open().unwrap();
    let stale = cut(&first);
    let current = cut(&first);
    assert!(!paste(&first, Some(stale)));
    assert!(paste(&first, Some(current)));
}

#[test]
fn unrelated_clipboards_and_external_cuts_are_supported() {
    let first = Clipboard::open().unwrap();
    let other = Clipboard::open().unwrap();
    let token = cut(&first);
    assert!(paste(&other, Some(token)));
    assert!(paste(&first, None));
    assert!(paste(&first, Some(token)));
}
