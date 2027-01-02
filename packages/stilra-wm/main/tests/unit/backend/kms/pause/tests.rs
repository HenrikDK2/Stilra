use std::io;
use stilra_sys::event::{Poll, Timer};
use wm::testing::internals::backend::kms::pause::disarm;

#[stilra_unit::test]
fn inactive_deadline_needs_no_timer_operation() {
    disarm(None, || panic!("an unarmed repaint timer needs no disarm")).unwrap();
}

#[stilra_unit::test]
fn replacement_disarm_reports_errors_and_clears_an_armed_timer_on_success() {
    assert!(disarm(Some(1), || Err(io::Error::other("timer rejected"))).is_err());
    let poll = Poll::new().unwrap();
    let timer = Timer::registered(&poll, 7).unwrap();
    timer.set_at(1).unwrap();
    disarm(Some(1), || timer.set_at(0)).unwrap();
    assert_eq!(poll.try_wait().unwrap(), None);
}

#[stilra_unit::test]
fn cooperative_restore_failure_does_not_abort_vt_pause() {
    let mut called = false;
    wm::testing::internals::backend::kms::pause::restore_for_pause(true, || {
        called = true;
        Err(io::Error::other("EACCES: drm master revoked"))
    });
    assert!(called);

    wm::testing::internals::backend::kms::pause::restore_for_pause(false, || {
        panic!("non-cooperative pause must not call restore_output")
    });
}
