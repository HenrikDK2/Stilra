//! XDG generates the session path from the caller's unique bus name and a user
//! token. Only the authenticated frontend can create a session. Never trust a
//! PID in an app-controlled token or a window's own app ID.
use super::{Env, GlobalShortcuts};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_dbus::{Kind, Message, Value};
use wm_portal_core::bus::Awaiting;

const DBUS: &str = "org.freedesktop.DBus";

fn sender(session: &str) -> Option<String> {
    let path = session.strip_prefix("/org/freedesktop/portal/desktop/session/")?;
    let (name, token) = path.split_once('/')?;
    let (major, minor) = name.split_once('_')?;
    if token.is_empty()
        || token.contains('/')
        || [major, minor]
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    Some(format!(":{major}.{minor}"))
}

pub(super) fn lookup(session: &str, ticket: u64, env: &mut Env) -> io::Result<Option<bool>> {
    let Some(sender) = sender(session) else {
        return Ok(Some(false));
    };
    let request = Message::bus("GetConnectionCredentials", vec![Value::String(sender)]);
    env.bus.call(request, Awaiting::ShortcutOwner(ticket))?;
    Ok(None)
}

/// Only a descriptor returned by the broker survives numeric PID reuse.
/// An unavailable or malformed credential disables the focused portal path.
fn process_descriptor(reply: &Message) -> Option<BorrowedFd<'_>> {
    if reply.sender.as_deref() != Some(DBUS) || reply.kind != Kind::Return {
        return None;
    }
    let [fields] = reply.body.as_slice() else {
        return None;
    };
    let credentials = fields.as_dict_sv().ok()?;
    let Value::Fd(index) = credentials.get("ProcessFD")? else {
        return None;
    };
    reply.fds.get(*index as usize).map(AsFd::as_fd)
}

impl GlobalShortcuts {
    pub fn owner_credentials(
        &mut self,
        ticket: u64,
        reply: &Message,
        env: &mut Env,
    ) -> io::Result<()> {
        let Some(pending) = self.pending.iter().find(|pending| pending.ticket == ticket) else {
            return Ok(());
        };

        if let Some(process) = process_descriptor(reply)
            && let Some(wm) = env.wm.as_deref_mut()
        {
            wm.identify_shortcut_owner(&pending.session, process);
            return Ok(());
        }
        let session = pending.session.clone();
        self.owner_status(&session, false, env)
    }

    pub fn owner_status(
        &mut self,
        session: &str,
        available: bool,
        env: &mut Env,
    ) -> io::Result<()> {
        let Some(index) = self
            .pending
            .iter()
            .position(|pending| pending.session == session && pending.focus_available.is_none())
        else {
            return Ok(());
        };
        let mut pending = self.pending.remove(index);
        pending.focus_available = Some(available);
        self.advance(pending, env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_spoofed_process_descriptors_fail_closed() {
        let request = Message::bus("GetConnectionCredentials", vec![]);
        let mut reply = request.reply(vec![Value::dict_sv([(
            "ProcessID".into(),
            Value::U32(123),
        )])]);
        reply.sender = Some(DBUS.into());
        assert!(process_descriptor(&reply).is_none());
        reply.body = vec![Value::dict_sv([("ProcessFD".into(), Value::Fd(0))])];
        assert!(process_descriptor(&reply).is_none());
        let file = std::fs::File::open("/dev/null").expect("open fixture");
        reply.fds.push(std::sync::Arc::new(file.into()));
        reply.sender = Some(":1.23".into());
        assert!(process_descriptor(&reply).is_none());
    }

    #[test]
    fn only_a_session_sender_identifies_the_client() {
        let session =
            |tail: &str| sender(&format!("/org/freedesktop/portal/desktop/session/{tail}"));
        assert_eq!(session("1_84/app_99").as_deref(), Some(":1.84"));
        for tail in [
            "",
            "app/token",
            "1_2/3_4/token",
            "1_4_extra/token",
            "_/token",
            "1_4/",
        ] {
            assert_eq!(session(tail), None);
        }
    }
}
