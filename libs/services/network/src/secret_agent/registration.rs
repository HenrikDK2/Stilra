use super::{
    AGENT, AGENT_CANCELED, ALLOW_INTERACTION, Get, INVALID, Job, MANAGER, MANAGER_PATH, NO_SECRETS,
    ONLY_SYSTEM, Operation, PATH, Profile, REQUEST_NEW, Request, SecretAgent, Secrets, VPN_HINTS,
};

use std::io;
use stilra_dbus::{Kind, Message, Value};

impl SecretAgent {
    pub(super) fn message(&mut self, mut call: Message) -> io::Result<()> {
        if let Some(change) = self.watch.handle(&mut self.bus, &call)? {
            return self.register(change.owner);
        }

        if self.registering.is_some() && self.registering == call.reply_serial {
            self.registering = None;

            if call.kind == Kind::Error {
                return Err(io::Error::other(
                    "NetworkManager rejected secret agent registration",
                ));
            }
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
                if flags & ONLY_SYSTEM != 0 {
                    self.bus
                        .send(call.error(NO_SECRETS, "Only system secrets requested"))?;

                    return Ok(());
                }

                Profile::parse(settings).and_then(|profile| {
                    let request = Request::Get(Box::new(Get {
                        path: path.clone(),
                        setting: setting.clone(),
                        fields: profile.request(setting, hints)?,
                        interactive: flags & ALLOW_INTERACTION != 0,
                        fresh: flags & REQUEST_NEW != 0,
                        values: Secrets::new(),
                        entered: Vec::new(),
                        flags: *flags,
                        hints: hints.clone(),
                        openvpn: profile.openvpn(setting),
                        challenge: None,
                        echo_challenge: false,
                    }));
                    Some((profile.uuid.to_owned(), profile.name.to_owned(), request))
                })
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

        call.body.clear();
        self.enqueue(Job {
            calls: vec![call],
            uuid,
            name,
            request,
        });

        Ok(())
    }

    fn register(&mut self, owner: Option<String>) -> io::Result<()> {
        self.clear_store()?;
        self.clear_dialog()?;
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
        if let Request::Get(get) = &job.request {
            let existing = self.active.iter_mut().chain(self.queue.iter_mut()).find(|pending| {
                pending.uuid == job.uuid
                    && pending.matches(&get.path, &get.setting)
                    && matches!(
                        &pending.request,
                        Request::Get(other) if other.flags == get.flags && other.hints == get.hints
                    )
            });

            if let Some(pending) = existing {
                pending.calls.append(&mut job.calls);

                return;
            }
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
