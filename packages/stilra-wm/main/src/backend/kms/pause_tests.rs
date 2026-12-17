use super::disarm;
use std::io;
use stilra_sys::event::{Poll, Timer};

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
