use super::*;
use wm_core_api::layout::Rect;

mod epoch;
mod mock;

#[test]
fn rejected_flip_watches_held_fence_once_even_without_capture() {
    let poll = Poll::new().unwrap();
    let mut readback = Readback::default();
    let (fence, peer) = std::os::unix::net::UnixStream::pair().unwrap();

    readback.hold(fence.into(), &poll).unwrap();
    peer.shutdown(std::net::Shutdown::Both).unwrap();
    drop(peer);
    assert!(poll.try_wait().unwrap().is_none());
    readback.watch_held(&poll).unwrap();
    readback.watch_held(&poll).unwrap();
    assert_eq!(poll.try_wait().unwrap(), Some(CAPTURE));
}

#[test]
fn window_delivery_waits_and_wakes_without_a_scene_copy() {
    let poll = Poll::new().unwrap();
    let mut readback = Readback::default();
    let (fence, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    readback.record(
        None::<std::iter::Empty<Rect>>,
        Rect::new(0, 0, 64, 32),
        true,
        Some(1),
    );
    assert!(readback.pending());
    assert_eq!(readback.area(), None);

    readback.hold(fence.into(), &poll).unwrap();
    assert!(poll.try_wait().unwrap().is_none());
    assert!(readback.holds_fence());
    peer.shutdown(std::net::Shutdown::Both).unwrap();
    drop(peer);
    assert_eq!(poll.try_wait().unwrap(), Some(CAPTURE));
    assert!(
        readback.pending(),
        "readiness alone does not retire the render"
    );

    let done = readback.complete();
    assert_eq!(done.damage, None);
    assert!(done.composition);
    assert_eq!(done.epoch, Some(1));
    assert!(!readback.pending());
    assert!(!readback.holds_fence());
    assert!(!readback.needs_watch());
}

#[test]
fn output_and_window_interests_finish_together_and_do_not_survive_the_next_record() {
    let mut readback = Readback::default();
    let area = Rect::new(0, 0, 64, 32);
    readback.record(Some(std::iter::once(area)), area, true, Some(2));
    assert_eq!(readback.area(), Some(area));
    assert!(readback.pending());
    let done = readback.complete();
    assert_eq!(done.damage, Some(area));
    assert!(done.composition);
    assert_eq!(done.epoch, Some(2));
    assert!(!readback.pending());

    readback.record(None::<std::iter::Empty<Rect>>, area, true, Some(3));
    assert!(readback.pending());
    readback.record(None::<std::iter::Empty<Rect>>, area, false, None);
    assert!(!readback.pending());
    assert!(!readback.needs_watch());
}

#[test]
fn only_a_capture_watches_the_fence() {
    let mut readback = Readback::default();
    assert!(!readback.needs_watch());
    readback.damage = Some(Rect::new(0, 0, 1, 1));
    assert!(readback.needs_watch());
}

#[test]
fn flip_reports_the_signal_time_of_an_unwatched_fence() {
    assert_eq!(at_flip(false, || Some(7)), AtFlip::Signalled(7));
    assert_eq!(
        at_flip(true, || panic!("a watched fence is not read")),
        AtFlip::Watched
    );
}

#[test]
fn late_fence_is_watched_for_that_frame() {
    assert_eq!(at_flip(false, || None), AtFlip::Late);
}

/// The software renderer hands out one description for every fence that is over.
#[test]
fn fences_of_one_description_can_be_watched_one_after_the_other() {
    let poll = Poll::new().unwrap();
    let over = stilra_sys::eventfd::EventFd::new(1, false).unwrap();
    let mut readback = Readback::default();

    for _ in 0..3 {
        let fence = over.try_clone().unwrap().into_fd();
        readback.record(
            None::<std::iter::Empty<Rect>>,
            Rect::default(),
            true,
            Some(1),
        );
        readback.hold(fence, &poll).unwrap();
        assert_eq!(poll.wait().unwrap(), CAPTURE);
        readback.unwatch(&poll);
        readback.complete();
        assert_eq!(poll.try_wait().unwrap(), None, "no wakeup is left behind");
    }

    // A frame that replaces one nobody waited for.
    for _ in 0..3 {
        let fence = over.try_clone().unwrap().into_fd();
        readback.composition_pending = true;
        readback.hold(fence, &poll).unwrap();
    }
}
