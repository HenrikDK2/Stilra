//! Signals queued while waiting for ReleaseDevice belong to the old lease.
use super::{DeviceId, Message, VecDeque};

pub(super) fn released(queue: &mut VecDeque<Message>, device: DeviceId, owner: &str, path: &str) {
    use stilra_dbus::{Kind, Value};

    queue.retain(|message| {
        !(message.kind == Kind::Signal
            && message.sender.as_deref() == Some(owner)
            && message.path.as_deref() == Some(path)
            && message.interface.as_deref() == Some(crate::SESSION)
            && matches!(
                message.member.as_deref(),
                Some("PauseDevice" | "ResumeDevice")
            )
            && matches!(message.body.as_slice(),
                [Value::U32(major), Value::U32(minor), _]
                if DeviceId(*major, *minor) == device))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SESSION;
    use stilra_dbus::Value;

    #[test]
    fn old_removal_cannot_revoke_a_reacquired_card() {
        let path = "/org/freedesktop/login1/session/c1";
        let owner = ":1.4";
        let gone = |minor, sender: &str, serial| {
            let mut body = DeviceId(226, minor).args();
            body.push(Value::String("gone".into()));
            let mut signal = Message::signal(path, SESSION, "PauseDevice", body);
            signal.sender = Some(sender.into());
            signal.serial = serial;
            signal
        };

        let mut queue = VecDeque::from([gone(0, owner, 1), gone(1, owner, 2), gone(0, ":1.5", 3)]);

        let mut pause = gone(0, owner, 5);
        pause.body[2] = Value::String("pause".into());
        let mut resume = gone(0, owner, 6);
        resume.member = Some("ResumeDevice".into());
        resume.body[2] = Value::Fd(0);
        let mut other_session = gone(0, owner, 7);
        other_session.path = Some("/org/freedesktop/login1/session/c2".into());
        let mut reply = gone(0, owner, 8);
        reply.kind = stilra_dbus::Kind::Return;
        queue.extend([pause, resume, other_session, reply]);

        released(&mut queue, DeviceId(226, 0), owner, path);
        // A later hot unplug on the same device must still reach the compositor.
        queue.push_back(gone(0, owner, 4));
        let serials: Vec<_> = queue.iter().map(|message| message.serial).collect();
        assert_eq!(serials, [2, 3, 7, 8, 4]);
    }
}
