use std::io;

use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::{secret, time::monotonic_ns};

use super::{
    AUTH_NS, Answer, Authentication, BUS, CONNECT_NS, Event, MountService, OPERATION, Phase,
    Prompt, trace,
};

mod identity;

const SIGN_IN: &str = "these steps follow a sign-in request";

impl MountService {
    pub(super) fn auth_message(
        &mut self,
        bus: &mut Connection,
        message: &Message,
    ) -> io::Result<Option<Event>> {
        if self
            .active
            .as_ref()
            .and_then(|active| active.authentication.as_ref())
            .and_then(|auth| auth.verification)
            .is_some_and(|serial| {
                message.reply_serial == Some(serial) && message.sender.as_deref() == Some(BUS)
            })
        {
            return self.verified(bus, message);
        }
        if message.kind != Kind::Call || message.interface.as_deref() != Some(OPERATION) {
            return Ok(None);
        }
        if message
            .path
            .as_ref()
            .is_some_and(|path| self.retired.contains(path))
        {
            abort(bus, message)?;
            return Ok(None);
        }
        let Some(active) = &mut self.active else {
            return Ok(None);
        };
        if message.path.as_deref() != Some(&active.callback)
            || !matches!(active.phase, Phase::Mount(_))
        {
            return Ok(None);
        }
        let Some(sender) = message
            .sender
            .as_deref()
            .filter(|sender| sender.starts_with(':'))
        else {
            return Ok(None);
        };
        if active
            .sender
            .as_deref()
            .is_some_and(|expected| sender != expected)
        {
            stilra_log::warn!(
                "network",
                request = active.request,
                phase = "authentication",
                reason = "sender_mismatch",
                "Rejected an unexpected GVfs authenticator"
            );
            bus.send(message.error(
                "org.freedesktop.DBus.Error.AccessDenied",
                "Unexpected authenticator",
            ))?;
            return Ok(None);
        }
        if message.member.as_deref() != Some("AskPassword") {
            abort(bus, message)?;
            return Ok(None);
        }
        if active.authentication.is_some() {
            abort(bus, message)?;
            return Ok(None);
        }
        let Some((prompt, flags)) = prompt(message) else {
            abort(bus, message)?;
            return self.fail(bus, invalid());
        };
        self.challenge = self.challenge.wrapping_add(1).max(1);
        let mut call = message.clone();
        call.body.clear();
        let verification = if active.sender.is_none() {
            Some(bus.send(Message::bus(
                "GetConnectionCredentials",
                vec![Value::String(sender.into())],
            ))?)
        } else {
            None
        };
        active.authentication = Some(Authentication {
            call,
            prompt: Some(prompt),
            challenge: self.challenge,
            verification,
            flags,
        });
        if verification.is_none() {
            return self.offer(bus);
        }
        trace(active.request, "authentication", "verifying");
        Ok(None)
    }

    fn verified(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        let active = self.active();
        if let Err(reason) = identity::verify(message, &active.location) {
            stilra_log::warn!(
                "network",
                request = active.request,
                phase = "authentication",
                reason = reason,
                error_kind = io::ErrorKind::PermissionDenied,
                "GVfs sign-in service verification failed"
            );
            return self.fail(
                bus,
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Could not verify the GVfs sign-in service. Restart GVfs and try again",
                ),
            );
        }
        let auth = active.authentication.as_mut().expect(SIGN_IN);
        auth.verification = None;
        active.sender = auth.call.sender.clone();
        self.offer(bus)
    }

    fn offer(&mut self, bus: &mut Connection) -> io::Result<Option<Event>> {
        if secret::disable_dumps().is_err() {
            stilra_log::warn!(
                "network",
                request = self.active().request,
                phase = "authentication",
                reason = "credential_protection",
                "Could not protect GVfs sign-in details"
            );
            return self.fail(
                bus,
                io::Error::other("Could not protect sign-in details. Restart Files and try again"),
            );
        }
        let active = self.active();
        let auth = active.authentication.as_mut().expect(SIGN_IN);
        active.deadline = monotonic_ns().saturating_add(AUTH_NS);
        trace(active.request, "authentication", "offered");
        Ok(auth.prompt.take().map(|prompt| Event::Authenticate {
            request: active.request,
            challenge: auth.challenge,
            prompt,
        }))
    }

    pub(in crate::app::network) fn answer(
        &mut self,
        bus: &mut Connection,
        request: u64,
        challenge: u64,
        mut answer: Answer,
    ) -> io::Result<()> {
        let Some(active) = &mut self.active else {
            return Ok(());
        };
        let Some(auth) = &active.authentication else {
            return Ok(());
        };
        if active.request != request || auth.challenge != challenge || auth.verification.is_some() {
            return Ok(());
        }
        let body = reply(&mut answer, auth.flags)?;
        let auth = active.authentication.take().expect(SIGN_IN);
        bus.send(auth.call.reply(body))?;
        trace(active.request, "authentication", "replied");
        active.deadline = monotonic_ns().saturating_add(CONNECT_NS);
        Ok(())
    }
}

fn clean(value: &str) -> bool {
    value.len() <= 4096 && !value.chars().any(char::is_control)
}

fn prompt(message: &Message) -> Option<(Prompt, u32)> {
    let [
        Value::String(_),
        Value::String(user),
        Value::String(domain),
        Value::U32(flags),
    ] = message.body.as_slice()
    else {
        return None;
    };
    if flags & !31 != 0 || !clean(user) || !clean(domain) {
        return None;
    }
    Some((Prompt::new(*flags, user.clone(), domain.clone()), *flags))
}

fn reply(answer: &mut Answer, flags: u32) -> io::Result<Vec<Value>> {
    let (password, username, domain, anonymous) = match answer {
        Answer::Anonymous if flags & 16 != 0 => (String::new(), String::new(), String::new(), true),
        Answer::Credentials {
            username,
            domain,
            password,
        } if clean(username) && clean(domain) && clean(password.text()) => {
            let secret = password.text().to_owned();
            password.clear();
            (
                secret,
                std::mem::take(username),
                std::mem::take(domain),
                false,
            )
        }
        _ => return Err(invalid()),
    };
    Ok(vec![
        Value::Bool(true),
        Value::Bool(false),
        Value::String(password),
        Value::String(username),
        Value::String(domain),
        Value::Bool(anonymous),
        Value::U32(0),
    ])
}

pub(super) fn abort(bus: &mut Connection, call: &Message) -> io::Result<()> {
    let body = match call.member.as_deref() {
        Some("AskPassword") => vec![
            Value::Bool(true),
            Value::Bool(true),
            Value::String(String::new()),
            Value::String(String::new()),
            Value::String(String::new()),
            Value::Bool(false),
            Value::U32(0),
        ],
        Some("AskQuestion" | "ShowProcesses") => {
            vec![Value::Bool(true), Value::Bool(true), Value::U32(0)]
        }
        Some("Aborted" | "ShowUnmountProgress") => Vec::new(),
        _ => {
            bus.send(call.error(
                "org.freedesktop.DBus.Error.UnknownMethod",
                "Unsupported GVfs operation",
            ))?;
            return Ok(());
        }
    };
    bus.send(call.reply(body)).map(drop)
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "The server requested unsupported authentication",
    )
}
