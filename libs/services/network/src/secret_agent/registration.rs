use super::{
    AGENT, AGENT_CANCELED, ALLOW_INTERACTION, Get, INVALID, Job, MANAGER, MANAGER_PATH, NO_SECRETS,
    Operation, PATH, Profile, REQUEST_NEW, Request, SecretAgent, Secrets,
};

use std::io;
use stilra_dbus::{Kind, Message, Value};

impl SecretAgent {
    pub(super) fn message(&mut self, mut call: Message) -> io::Result<()> {
        if let Some(change) = self.watch.handle(&mut self.bus, &call)? {
            self.clear_store()?;
            self.queue.clear();
            self.active = None;
            self.owner = change.owner;

            if let Some(owner) = &self.owner {
                self.bus.send(Message::call(
                    owner,
                    MANAGER_PATH,
                    MANAGER,
                    "Register",
                    vec![Value::String("org.stilra.NetworkAgent".into())],
                ))?;
            }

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
                self.cancel(path, setting)?;
                Profile::parse(settings).and_then(|profile| {
                    let request = Request::Get(Get {
                        path: path.clone(),
                        setting: setting.clone(),
                        fields: profile.request(setting, hints)?,
                        interactive: flags & ALLOW_INTERACTION != 0,
                        fresh: flags & REQUEST_NEW != 0,
                        values: Secrets::new(),
                        entered: Vec::new(),
                    });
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
        self.queue.push_back(Job {
            call,
            uuid,
            name,
            request,
        });

        Ok(())
    }

    fn cancel(&mut self, path: &str, setting: &str) -> io::Result<()> {
        if self
            .active
            .as_ref()
            .is_some_and(|job| job.matches(path, setting))
        {
            self.clear_store()?;
            self.finish_error(AGENT_CANCELED, "Canceled by NetworkManager")?;
        }

        while let Some(index) = self.queue.iter().position(|job| job.matches(path, setting)) {
            let job = self.queue.remove(index).unwrap();
            self.bus
                .send(job.call.error(AGENT_CANCELED, "Canceled by NetworkManager"))?;
        }

        Ok(())
    }
}
