//! KMS sends `locked` from the page flip of the first frame composed while locked.
use crate::testing::pass::session_lock::LockPeer;
use stilra_sys_display::drm::FlipEvent;
use wm_backend_kms::timing::complete;

fn event(user_data: u64, page_flip: bool) -> FlipEvent {
    FlipEvent {
        sequence: user_data as u32,
        seconds: 1,
        microseconds: 0,
        crtc: 0,
        user_data,
        page_flip,
    }
}

#[stilra_unit::test]
fn locked_follows_the_flip_not_the_commit_or_a_vblank() {
    let mut peer = LockPeer::new();
    let queued = peer.compose();
    peer.lock();
    let frame = peer.compose();
    peer.pump();
    assert_eq!(
        peer.events.locked, 0,
        "composed and committed, not presented"
    );
    complete(&mut peer.state, &event(queued, true), 60_000, false);
    complete(&mut peer.state, &event(frame, false), 60_000, false);
    peer.pump();
    assert_eq!(peer.events.locked, 0, "older flip and vblank-only events");
    complete(&mut peer.state, &event(frame, true), 60_000, false);
    peer.pump();
    assert_eq!(peer.events.locked, 1);
}
