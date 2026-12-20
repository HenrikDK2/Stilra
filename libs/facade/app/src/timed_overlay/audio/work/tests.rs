use super::Work;
use crate::timed_overlay::content::Content;
use std::{io, ops::ControlFlow, time::Duration};

fn content() -> Content<&'static str> {
    Content::new(Duration::from_nanos(10))
}

fn microphone(muted: bool) -> &'static str {
    if muted { "muted" } else { "live" }
}

#[test]
fn ordinary_wait_keeps_its_first_deadline_and_command_order() {
    let mut content = content();
    let mut work = Work::<i32, &str>::new();
    let first = content.request();
    let second = content.request();
    work.queue_audio(first, 5, 30);
    work.queue_audio(second, -5, 40);

    assert_eq!(work.deadline(), Some(30));
    assert!(!work.expire_audio(29));
    assert_eq!(work.take_audio(), vec![(first, 5), (second, -5)]);
    assert!(!work.pending());
    assert_eq!(work.deadline(), None);
}

#[test]
fn ordinary_timeout_preserves_source_work_and_its_deadline() {
    let mut content = content();
    let mut work = Work::new();
    work.queue_audio(content.request(), 5, 30);
    let source = content.request();
    work.queue_source(source, microphone, 40);
    work.source_active = true;

    assert_eq!(work.deadline(), Some(30));
    assert!(work.expire_audio(30));
    assert!(work.take_audio().is_empty());
    assert!(work.pending());
    assert!(work.source_active);
    assert_eq!(work.deadline(), Some(40));
    assert!(!work.source_expired(39));
    assert!(work.source_expired(40));
    assert_eq!(
        work.source_result(Ok(true)).unwrap(),
        Some((source, "muted"))
    );
    assert!(!work.pending());
}

#[test]
fn ordinary_timeout_keeps_a_newer_visible_card_until_its_own_expiry() {
    let mut content = content();
    let mut work = Work::<i32, &str>::new();
    work.queue_audio(content.request(), 5, 30);
    let newer = content.request();
    assert!(content.complete(newer, "caps", 25));

    assert!(work.expire_audio(30));
    assert_eq!(
        content.advance(30, work.pending()),
        ControlFlow::Continue(false)
    );
    assert_eq!(content.visible, Some(("caps", 35)));
    assert_eq!(content.advance(35, work.pending()), ControlFlow::Break(()));
}

#[test]
fn expired_card_keeps_queued_mutation_until_readiness() {
    let mut content = content();
    let mut work = Work::<i32, &str>::new();
    let first = content.request();
    assert!(content.complete(first, "caps", 0));
    let audio = content.request();
    work.queue_audio(audio, 5, 30);

    assert_eq!(
        content.advance(10, work.pending()),
        ControlFlow::Continue(true)
    );
    assert!(content.visible.is_none());
    assert!(!work.expire_audio(15));
    let mut volume = 50;
    for (revision, delta) in work.take_audio() {
        volume += delta;
        assert!(content.complete(revision, "volume", 15));
    }

    assert_eq!(volume, 55);
    assert_eq!(content.visible, Some(("volume", 25)));
    assert!(!work.pending());
}

#[test]
fn queued_mutations_apply_without_replacing_a_later_card() {
    let mut content = content();
    let mut work = Work::<i32, &str>::new();
    work.queue_audio(content.request(), 5, 30);
    work.queue_audio(content.request(), -5, 35);
    let latest = content.request();
    assert!(content.complete(latest, "layout", 5));

    let mut volume = 50;
    for (revision, delta) in work.take_audio() {
        volume += delta;
        assert!(!content.complete(revision, "volume", 6));
    }

    assert_eq!(volume, 50);
    assert_eq!(content.visible, Some(("layout", 15)));
}

#[test]
fn source_readbacks_keep_order_and_only_present_the_latest_request() {
    let mut content = content();
    let mut work = Work::<(), &str>::new();
    let first = content.request();
    work.queue_source(first, microphone, 30);
    let second = content.request();
    work.queue_source(second, microphone, 40);
    work.source_active = true;

    let (revision, reading) = work.source_result(Ok(true)).unwrap().unwrap();
    assert_eq!((revision, reading), (first, "muted"));
    assert!(!content.complete(revision, reading, 5));
    assert!(!work.source_active);
    assert_eq!(work.deadline(), Some(40));
    work.source_active = true;
    let (revision, reading) = work.source_result(Ok(false)).unwrap().unwrap();
    assert!(content.complete(revision, reading, 6));
    assert_eq!(content.visible, Some(("live", 16)));
    assert!(!work.source_active);
    assert!(!work.pending());
}

#[test]
fn source_readback_does_not_replace_a_newer_synchronous_card() {
    let mut content = content();
    let mut work = Work::<(), &str>::new();
    work.queue_source(content.request(), microphone, 30);
    let latest = content.request();
    assert!(content.complete(latest, "caps", 5));

    let (revision, reading) = work.source_result(Ok(true)).unwrap().unwrap();
    assert_eq!(reading, "muted");
    assert!(!content.complete(revision, reading, 6));
    assert_eq!(content.visible, Some(("caps", 15)));
}

#[test]
fn source_error_clears_remaining_confirmations() {
    let mut content = content();
    let mut work = Work::<(), &str>::new();
    work.queue_source(content.request(), microphone, 30);
    work.queue_source(content.request(), microphone, 40);
    work.source_active = true;

    let error = work
        .source_result(Err(io::ErrorKind::PermissionDenied.into()))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert!(!work.has_source());
    assert!(!work.source_active);
    assert!(!work.pending());
    assert_eq!(work.deadline(), None);
}

#[test]
fn disconnection_clears_both_queues_without_shortening_visible_content() {
    let mut content = content();
    let mut work = Work::new();
    work.queue_audio(content.request(), 5, 30);
    work.queue_source(content.request(), microphone, 40);
    work.source_active = true;
    let latest = content.request();
    assert!(content.complete(latest, "layout", 5));

    work.disconnected();
    assert!(!work.pending());
    assert!(!work.source_active);
    assert_eq!(work.deadline(), None);
    assert!(work.take_audio().is_empty());
    assert_eq!(work.source_result(Ok(true)).unwrap(), None);
    assert_eq!(
        content.advance(6, work.pending()),
        ControlFlow::Continue(false)
    );
    assert_eq!(content.advance(15, work.pending()), ControlFlow::Break(()));
}

#[test]
fn repeated_microphone_requests_cannot_extend_the_first_deadline() {
    let mut content = content();
    let mut work = Work::<(), &str>::new();
    work.queue_source(content.request(), microphone, 30);
    let next = content.request();
    work.queue_source(next, microphone, 50);
    assert_eq!(work.deadline(), Some(30));
    assert!(!work.expire_source(30));
    assert_eq!(work.deadline(), Some(50));
    assert_eq!(work.source_result(Ok(true)).unwrap(), Some((next, "muted")));
}

#[test]
fn active_timeout_retires_confirmation_without_dropping_volume_or_brightness() {
    let mut content = content();
    let mut work = Work::new();
    work.queue_source(content.request(), microphone, 30);
    work.source_active = true;
    let volume = content.request();
    work.queue_audio(volume, 5, 40);
    let brightness = content.request();
    assert!(content.complete(brightness, "brightness", 25));
    assert!(work.expire_source(30));
    assert!(!work.source_active);
    assert_eq!(work.deadline(), Some(40));
    assert_eq!(work.take_audio(), [(volume, 5)]);
    assert_eq!(content.visible, Some(("brightness", 35)));
}

#[test]
fn slow_dispatch_drops_every_expired_toggle_before_advancing() {
    let mut content = content();
    let mut work = Work::<(), &str>::new();
    for deadline in [30, 50, 70] {
        work.queue_source(content.request(), microphone, deadline);
    }
    work.source_active = true;
    assert!(work.expire_source(70));
    assert!(!work.pending());
    assert_eq!(work.source_result(Ok(true)).unwrap(), None);
}
