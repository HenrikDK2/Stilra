use super::{
    AGENT, AGENT_CANCELED, ALLOW_INTERACTION, Get, INVALID, Job, MANAGER, MANAGER_PATH, NO_SECRETS,
    ONLY_SYSTEM, Operation, PATH, Profile, REQUEST_NEW, Request, SecretAgent, Secrets,
    USER_CANCELED, VPN_HINTS, profile,
};

use std::io;
use stilra_dbus::{Kind, Message, Value};

mod context;
pub(super) use context::Context;

impl SecretAgent {
    pub(super) fn message(&mut self, call: &mut Message) -> io::Result<()> {
        if let Some(change) = self.watch.handle(&mut self.bus, call)? {
            return self.register(change.owner);
        }

        if registration_reply(self.owner.as_deref(), &mut self.registering, call)? {
            return Ok(());
        }

        if self.identity_reply(call)? || self.restart_reply(call)? || self.vpn_cancel_reply(call)? {
            return Ok(());
        }

        if call.kind != Kind::Call {
            return Ok(());
        }

        if self.owner.is_none()
            || call.sender != self.owner
            || call.path.as_deref() != Some(PATH)
            || call.interface.as_deref() != Some(AGENT)
        {
            self.bus
                .send(call.error("org.freedesktop.DBus.Error.AccessDenied", "Access denied"))?;
            return Ok(());
        }

        let request = match (call.member.as_deref(), call.body.as_slice()) {
            (
                Some("GetSecrets"),
                [
                    settings,
                    Value::Path(path),
                    Value::String(setting),
                    Value::Array(_, hints),
                    Value::U32(flags),
                ],
            ) => {
                if setting == profile::VPN
                    && self.vpn_cancels.iter().any(|cancel| cancel.path == *path)
                {
                    self.bus
                        .send(call.error(USER_CANCELED, "Canceled by user"))?;
                    return Ok(());
                }

                if flags & ONLY_SYSTEM != 0 {
                    self.bus
                        .send(call.error(NO_SECRETS, "Only system secrets requested"))?;

                    return Ok(());
                }

                get_request(settings, path, setting, hints, *flags)
            }
            (Some("CancelGetSecrets"), [Value::Path(path), Value::String(setting)]) => {
                self.cancel(path, setting)?;
                self.bus.send(call.reply(vec![]))?;
                return Ok(());
            }
            (Some(member @ ("SaveSecrets" | "DeleteSecrets")), [settings, Value::Path(_)]) => {
                Profile::parse(settings).map(|profile| {
                    let operation = if member == "SaveSecrets" {
                        let entries = profile.saved();
                        (!entries.is_empty()).then(|| Operation::Save(entries.into()))
                    } else {
                        Some(Operation::Delete)
                    };
                    (
                        profile.uuid.to_owned(),
                        profile.name.to_owned(),
                        Request::Change(operation),
                    )
                })
            }
            _ => {
                self.bus
                    .send(call.error(INVALID, "Unsupported secret agent request"))?;
                return Ok(());
            }
        };

        let Some((uuid, name, request)) = request else {
            self.bus
                .send(call.error(NO_SECRETS, "No supported secrets"))?;
            return Ok(());
        };

        call.erase_body();
        let mut request = request;

        if let Request::Get(get) = &mut request
            && let Some(values) = self.restarted_secrets(get, &uuid)?
        {
            get.values.extend(values);
        }

        self.enqueue(Job {
            calls: vec![call.clone()],
            uuid,
            name,
            request,
        });

        Ok(())
    }

    fn register(&mut self, owner: Option<String>) -> io::Result<()> {
        self.clear_store()?;
        self.clear_dialog()?;
        self.clear_identity_update()?;
        self.clear_restart()?;
        self.queue.clear();
        self.active = None;
        self.owner = owner;
        self.registering = None;

        if let Some(owner) = &self.owner {
            self.registering = Some(self.bus.send(Message::call(
                owner,
                MANAGER_PATH,
                MANAGER,
                "RegisterWithCapabilities",
                vec![
                    Value::String("org.stilra.NetworkAgent".into()),
                    Value::U32(VPN_HINTS),
                ],
            ))?);
        }

        Ok(())
    }

    fn enqueue(&mut self, mut job: Job) {
        if let Some(pending) = self
            .active
            .iter_mut()
            .chain(self.queue.iter_mut())
            .find(|pending| pending.same_request(&job))
        {
            pending.calls.append(&mut job.calls);
            return;
        }

        self.queue.push_back(job);
    }

    fn cancel(&mut self, path: &str, setting: &str) -> io::Result<()> {
        if self
            .active
            .as_ref()
            .is_some_and(|job| job.matches(path, setting))
        {
            self.clear_store()?;
            self.clear_dialog()?;
            self.clear_identity_update()?;
            self.finish_error(AGENT_CANCELED, "Canceled by NetworkManager")?;
        }

        while let Some(index) = self.queue.iter().position(|job| job.matches(path, setting)) {
            let job = self.queue.remove(index).unwrap();

            for call in job.calls {
                self.bus
                    .send(call.error(AGENT_CANCELED, "Canceled by NetworkManager"))?;
            }
        }

        Ok(())
    }
}

fn registration_reply(
    owner: Option<&str>,
    registering: &mut Option<u32>,
    reply: &Message,
) -> io::Result<bool> {
    if registering.is_none()
        || *registering != reply.reply_serial
        || !matches!(reply.kind, Kind::Return | Kind::Error)
        || owner.is_none()
        || (reply.sender.as_deref() != owner
            && !(reply.kind == Kind::Error
                && reply.sender.as_deref() == Some("org.freedesktop.DBus")))
    {
        return Ok(false);
    }

    *registering = None;
    if reply.kind == Kind::Error {
        return Err(io::Error::other(
            "NetworkManager rejected secret agent registration",
        ));
    }
    Ok(true)
}

fn get_request(
    settings: &Value,
    path: &str,
    setting: &str,
    hints: &[Value],
    flags: u32,
) -> Option<(String, String, Request)> {
    let profile = Profile::parse(settings)?;
    let fields = profile.request(setting, hints)?;
    let fresh = flags & REQUEST_NEW != 0;
    let mut values = Secrets::new();

    if !fresh {
        values.extend(
            profile
                .supplied(setting)
                .into_iter()
                .filter(|(key, value)| !value.is_empty() && fields.accepts_supplied(setting, key)),
        );
    }

    let openvpn = profile.openvpn(setting);
    let identity = profile.identity(setting);
    let original = Context::new(&fields, &values, openvpn.as_ref(), identity.as_deref());
    let request = Request::Get(Box::new(Get {
        path: path.into(),
        setting: setting.into(),
        original,
        fields,
        interactive: flags & ALLOW_INTERACTION != 0,
        fresh,
        values,
        flags,
        hints: hints.to_vec(),
        openvpn,
        challenge: None,
        identity,
        identity_update: None,
        saving: None,
        error: fresh.then_some("Enter fresh credentials to continue."),
        restart: None,
    }));

    Some((profile.uuid.into(), profile.name.into(), request))
}

#[cfg(test)]
mod tests;
