use super::Content;
use std::{ops::ControlFlow, time::Duration};

#[test]
fn pending_work_outlives_the_visible_card() {
    let mut content = Content::new(Duration::from_nanos(10));
    let revision = content.request();
    assert!(content.complete(revision, "caps", 0));

    assert_eq!(content.advance(9, true), ControlFlow::Continue(false));
    assert_eq!(content.advance(10, true), ControlFlow::Continue(true));
    assert!(content.visible.is_none());
    assert_eq!(content.advance(11, true), ControlFlow::Continue(false));
    assert_eq!(content.advance(11, false), ControlFlow::Break(()));
}

#[test]
fn initial_wait_ends_when_pending_work_is_cleared() {
    let mut content = Content::<()>::new(Duration::from_nanos(10));

    assert_eq!(content.advance(0, true), ControlFlow::Continue(false));
    assert_eq!(content.advance(30, false), ControlFlow::Break(()));
}

#[test]
fn late_completion_keeps_the_newer_card_and_its_deadline() {
    let mut content = Content::new(Duration::from_nanos(10));
    let older = content.request();
    let newer = content.request();
    assert!(content.complete(newer, "layout", 5));
    assert!(!content.complete(older, "volume", 9));

    assert_eq!(content.visible, Some(("layout", 15)));
    assert_eq!(content.advance(14, false), ControlFlow::Continue(false));
    assert_eq!(content.advance(15, false), ControlFlow::Break(()));
}

#[test]
fn newer_request_suppresses_older_completion_before_it_is_ready() {
    let mut content = Content::new(Duration::from_nanos(10));
    let older = content.request();
    let newer = content.request();

    assert!(!content.complete(older, "volume", 5));
    assert!(content.visible.is_none());
    assert!(content.complete(newer, "microphone", 6));
    assert_eq!(content.visible, Some(("microphone", 16)));
}

#[test]
fn current_completion_restarts_the_visibility_lifetime() {
    let mut content = Content::new(Duration::from_nanos(10));
    let first = content.request();
    assert!(content.complete(first, 1, 0));
    let second = content.request();
    assert!(content.complete(second, 2, 8));

    assert_eq!(content.advance(10, false), ControlFlow::Continue(false));
    assert_eq!(content.visible, Some((2, 18)));
    assert_eq!(content.advance(18, false), ControlFlow::Break(()));
}
