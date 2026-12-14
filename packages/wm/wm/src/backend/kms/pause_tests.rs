use super::*;
use std::{io::Write, os::unix::net::UnixStream, time::Duration};
use stilra_sys::event::{Poll, Timer, wait_readable};

#[derive(Debug, PartialEq, Eq)]
struct Active {
    deadline: Option<u64>,
    due: bool,
    pending: Option<u64>,
    callback: Option<u64>,
}

fn sources() -> (Poll, Timer, UnixStream, UnixStream) {
    let poll = Poll::new().unwrap();
    let timer = Timer::registered(&poll, 7).unwrap();
    let (card, peer) = UnixStream::pair().unwrap();
    poll.watch(card.as_fd(), 6).unwrap();
    (poll, timer, card, peer)
}

fn expired(timer: &Timer) -> u64 {
    let deadline = stilra_sys::time::monotonic_ns();
    timer.set_at(deadline).unwrap();
    assert!(wait_readable(timer.as_fd(), Duration::from_secs(1)).unwrap());
    deadline
}

#[test]
fn failed_timer_disarm_preserves_the_active_session_and_its_deadline() {
    let (poll, timer, card, _peer) = sources();
    let deadline = Some(expired(&timer));
    let mut active = Some(Active {
        deadline,
        due: false,
        pending: Some(41),
        callback: Some(42),
    });
    let mut unwatch_called = false;
    let result = take_after_pause(&mut active, |session| {
        prepare(
            (&mut session.deadline, &mut session.due),
            || Err(io::Error::other("disarm rejected")),
            || {
                unwatch_called = true;
                poll.unwatch(card.as_fd())
            },
        )
        .map_err(|error| error.to_string())
    });
    assert!(matches!(result, Err(error) if error == "disarm rejected"));
    assert!(!unwatch_called);
    assert_eq!(
        active,
        Some(Active {
            deadline,
            due: false,
            pending: Some(41),
            callback: Some(42)
        })
    );
    assert_eq!(
        poll.try_wait().unwrap(),
        Some(7),
        "the original timer is still armed"
    );
}

#[test]
fn failed_card_unwatch_keeps_readiness_and_replaces_the_deadline_with_due() {
    for armed in [false, true] {
        let (poll, timer, card, mut peer) = sources();
        let mut active = Some(Active {
            deadline: armed.then(|| expired(&timer)),
            due: false,
            pending: Some(51),
            callback: Some(52),
        });
        let result = take_after_pause(&mut active, |session| {
            prepare(
                (&mut session.deadline, &mut session.due),
                || timer.set_at(0),
                // A failed DEL leaves the live registration in place.
                || Err(io::Error::other("unwatch rejected")),
            )
            .map_err(|error| error.to_string())
        });
        assert!(matches!(result, Err(error) if error == "unwatch rejected"));
        assert_eq!(
            active,
            Some(Active {
                deadline: None,
                due: true,
                pending: Some(51),
                callback: Some(52)
            })
        );
        assert_eq!(
            poll.try_wait().unwrap(),
            None,
            "the expired timer was disarmed"
        );
        peer.write_all(&[1]).unwrap();
        assert_eq!(
            poll.try_wait().unwrap(),
            Some(6),
            "old card events still dispatch"
        );
        drop(card);
    }
}

#[test]
fn successful_preparation_removes_the_watch_before_transferring_the_session() {
    let (poll, timer, card, mut peer) = sources();
    let mut active = Some(Active {
        deadline: Some(expired(&timer)),
        due: true,
        pending: Some(61),
        callback: Some(62),
    });
    let paused = take_after_pause(&mut active, |session| {
        prepare(
            (&mut session.deadline, &mut session.due),
            || timer.set_at(0),
            || poll.unwatch(card.as_fd()),
        )
        .map_err(|error| error.to_string())
    })
    .unwrap();
    assert!(active.is_none());
    assert_eq!(
        paused,
        Active {
            deadline: None,
            due: false,
            pending: Some(61),
            callback: Some(62)
        }
    );
    peer.write_all(&[1]).unwrap();
    assert_eq!(
        poll.try_wait().unwrap(),
        None,
        "old sources are no longer ready"
    );
}
