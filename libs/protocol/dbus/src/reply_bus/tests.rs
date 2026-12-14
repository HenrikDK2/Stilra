use super::*;
use std::cell::Cell;

#[test]
fn take_from_owner_keeps_pending_entry_when_another_peer_spoofs_serial() {
    let mut tracker = ReplyTracker::default();
    tracker.awaiting.insert(7, ":1.42");

    let mut spoof = Message::call("a.b", "/", "a.b", "M", vec![]).reply(vec![]);
    spoof.reply_serial = Some(7);
    spoof.sender = Some(":1.99".into());
    assert!(
        tracker
            .take_from_owner(&spoof, |owner| Some(*owner))
            .is_none()
    );

    let mut real = Message::call("a.b", "/", "a.b", "M", vec![]).reply(vec![]);
    real.reply_serial = Some(7);
    real.sender = Some(":1.42".into());
    assert_eq!(
        tracker.take_from_owner(&real, |owner| Some(*owner)),
        Some(":1.42")
    );
}

#[test]
fn reply_origins_preserve_pending_context_until_an_accepted_reply() {
    const BROKER: &str = "org.freedesktop.DBus";
    for (owner, sender, accepted) in [
        (Some(":1.42"), Some(":1.42"), [false, true, true, false]),
        (Some(":1.42"), Some(":1.99"), [false; 4]),
        (Some(":1.42"), Some(BROKER), [false, false, true, false]),
        (Some(":1.42"), None, [false; 4]),
        (None, Some(":1.42"), [false; 4]),
        (None, Some(BROKER), [false, false, true, false]),
        (None, None, [false; 4]),
        (Some(BROKER), Some(BROKER), [false, true, true, false]),
        (Some(BROKER), Some(":1.42"), [false; 4]),
        (Some(BROKER), None, [false; 4]),
    ] {
        for (kind, accepted) in [Kind::Call, Kind::Return, Kind::Error, Kind::Signal]
            .into_iter()
            .zip(accepted)
        {
            let mut reply = Message::bus("GetNameOwner", vec![]);
            reply.kind = kind;
            reply.reply_serial = Some(7);
            reply.sender = sender.map(str::to_owned);
            for entry_owner in [false, true] {
                let mut tracker = ReplyTracker::default();
                tracker.awaiting.insert(7, owner);
                let result = if entry_owner {
                    tracker.take_from_owner(&reply, |owner| *owner)
                } else {
                    tracker.take_from(&reply, owner)
                };
                assert_eq!(
                    result,
                    accepted.then_some(owner),
                    "{kind:?}, {owner:?}, {sender:?}"
                );
                assert_eq!(tracker.awaiting.contains_key(&7), !accepted);
            }
        }
    }
}

#[test]
fn expected_owner_is_read_only_after_reply_context_is_available() {
    for (kind, serial, sender, reads) in [
        (Kind::Call, Some(7), Some(":1.42"), 0),
        (Kind::Signal, Some(7), Some(":1.42"), 0),
        (Kind::Return, None, Some(":1.42"), 0),
        (Kind::Return, Some(7), None, 0),
        (Kind::Return, Some(8), Some(":1.42"), 0),
        (Kind::Return, Some(7), Some(":1.99"), 1),
        (Kind::Error, Some(7), Some(":1.99"), 1),
    ] {
        let mut tracker = ReplyTracker::default();
        tracker.awaiting.insert(7, ":1.42");
        let mut reply = Message::bus("GetNameOwner", vec![]);
        reply.kind = kind;
        reply.reply_serial = serial;
        reply.sender = sender.map(str::to_owned);
        let calls = Cell::new(0);
        assert!(
            tracker
                .take_from_owner(&reply, |owner| {
                    calls.set(calls.get() + 1);
                    Some(*owner)
                })
                .is_none()
        );
        assert_eq!(calls.get(), reads);
        assert_eq!(tracker.awaiting.get(&7), Some(&":1.42"));
    }
}
