use std::io;

use stilra_dbus::{Kind, Message, Value};

use super::{Get, KEYRING_TIMEOUT_NS, Request, SecretAgent, Secrets, profile, restart::Activation};

use crate::PROFILE;
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const TO_DISK: u32 = 1;
const IN_MEMORY: u32 = 2;
const NO_REAPPLY: u32 = 0x40;

pub(super) struct Update {
    serial: u32,
    stage: Stage,
    identity: String,
    answers: Secrets,
    remember: bool,
    /// Restoring an identity from the keyring continues the request after the
    /// profile write instead of finishing with dialog answers.
    restore: bool,
}

impl Update {
    pub(super) fn restoring(&self) -> bool {
        self.restore
    }
}

enum Stage {
    Storage,
    Settings { flags: u32, version: Option<u64> },
    Commit,
    Active,
}

impl SecretAgent {
    pub(super) fn active_get(&mut self) -> Option<&mut Get> {
        match &mut self.active.as_mut()?.request {
            Request::Get(get) => Some(get),
            Request::Change(_) => None,
        }
    }

    fn profile_call(&mut self, interface: &str, method: &str, body: Vec<Value>) -> io::Result<u32> {
        let job = self.active.as_ref().unwrap();
        let Request::Get(get) = &job.request else {
            unreachable!();
        };

        self.bus.send(Message::call(
            self.owner.as_deref().unwrap(),
            &get.path,
            interface,
            method,
            body,
        ))
    }

    pub(super) fn update_identity(
        &mut self,
        identity: String,
        answers: Secrets,
        remember: bool,
    ) -> io::Result<()> {
        self.begin_update(identity, answers, remember, false)
    }

    /// Write an identity found in the keyring to the runtime profile, then continue the request.
    pub(super) fn restore_identity(&mut self, identity: String) -> io::Result<()> {
        self.begin_update(identity, Secrets::new(), false, true)
    }

    fn begin_update(
        &mut self,
        identity: String,
        answers: Secrets,
        remember: bool,
        restore: bool,
    ) -> io::Result<()> {
        let serial =
            self.profile_call(PROPERTIES, "GetAll", vec![Value::String(PROFILE.into())])?;
        let get = self.active_get().unwrap();
        get.error = None;
        get.identity_update = Some(Update {
            serial,
            stage: Stage::Storage,
            identity,
            answers,
            remember,
            restore,
        });
        self.timer.set(KEYRING_TIMEOUT_NS)
    }

    pub(super) fn clear_identity_update(&mut self) -> io::Result<()> {
        if self
            .active_get()
            .and_then(|get| get.identity_update.take())
            .is_some()
        {
            self.timer.set(0)?;
        }

        Ok(())
    }

    pub(super) fn identity_timeout(&mut self) -> io::Result<()> {
        let Some(get) = self.active_get() else {
            return Ok(());
        };

        match get.identity_update.take() {
            Some(update) => {
                self.identity_failed(update.restore, "Network profile update timed out.")
            }
            None => Ok(()),
        }
    }

    fn identity_failed(&mut self, restore: bool, message: &'static str) -> io::Result<()> {
        if restore {
            self.after_storage()
        } else {
            self.active_get().unwrap().error = Some(message);
            Ok(())
        }
    }

    pub(super) fn identity_reply(&mut self, reply: &mut Message) -> io::Result<bool> {
        if !matches!(reply.kind, Kind::Return | Kind::Error)
            || (reply.sender != self.owner
                && reply.sender.as_deref() != Some("org.freedesktop.DBus"))
        {
            return Ok(false);
        }

        let Some(get) = self.active_get() else {
            return Ok(false);
        };

        let Some(update) = get.identity_update.as_ref() else {
            return Ok(false);
        };

        if reply.reply_serial != Some(update.serial) {
            return Ok(false);
        }

        let mut update = get.identity_update.take().unwrap();
        self.timer.set(0)?;

        if reply.kind == Kind::Error && !matches!(update.stage, Stage::Active) {
            let denied = reply
                .error_name
                .as_deref()
                .is_some_and(|name| name.ends_with(".PermissionDenied"));
            self.identity_failed(
                update.restore,
                if denied {
                    "Could not update the network profile. Check your permissions."
                } else {
                    "Could not update the network profile. Try again."
                },
            )?;
            return Ok(true);
        }

        match update.stage {
            Stage::Storage => {
                let Some((flags, version)) = profile_storage(reply) else {
                    self.identity_failed(
                        update.restore,
                        "Could not determine whether the network profile is saved.",
                    )?;
                    return Ok(true);
                };

                update.serial = self.profile_call(PROFILE, "GetSettings", vec![])?;
                update.stage = Stage::Settings { flags, version };
            }
            Stage::Settings { flags, version } => {
                let job = self.active.as_ref().unwrap();
                let Request::Get(get) = &job.request else {
                    unreachable!();
                };

                let flags = if get.setting == profile::VPN && !update.remember {
                    IN_MEMORY
                } else {
                    flags
                };
                let Some(settings) =
                    updated_settings(reply, job.uuid.as_str(), &get.setting, &update.identity)
                else {
                    self.identity_failed(
                        update.restore,
                        "Could not read the current network profile.",
                    )?;
                    return Ok(true);
                };

                update.serial = self.profile_call(
                    PROFILE,
                    "Update2",
                    vec![
                        settings,
                        Value::U32(flags | NO_REAPPLY),
                        Value::dict_sv(
                            version.map(|version| ("version-id".into(), Value::U64(version))),
                        ),
                    ],
                )?;
                update.stage = Stage::Commit;
            }
            Stage::Commit => {
                update.serial = self.query_activations()?;
                update.stage = Stage::Active;
            }
            Stage::Active => {
                let get = self.active_get().unwrap();
                get.restart = reply
                    .body
                    .pop()
                    .and_then(|objects| Activation::find(objects, &get.path, &get.setting));
                self.active_get().unwrap().identity = Some(update.identity);

                if update.restore {
                    self.after_storage()?;
                } else {
                    self.accept_answers(update.answers, update.remember)?;
                }

                return Ok(true);
            }
        }

        self.active_get().unwrap().identity_update = Some(update);
        self.timer.set(KEYRING_TIMEOUT_NS)?;

        Ok(true)
    }
}

fn profile_storage(reply: &Message) -> Option<(u32, Option<u64>)> {
    let properties = reply.body.first()?.as_dict_sv().ok()?;

    let flags = match properties.get("Unsaved")? {
        Value::Bool(true) => IN_MEMORY,
        Value::Bool(false) => TO_DISK,
        _ => return None,
    };

    let version = match properties.get("VersionId") {
        Some(Value::U64(version)) => Some(*version),
        _ => None,
    };

    Some((flags, version))
}

fn updated_settings(reply: &Message, uuid: &str, setting: &str, identity: &str) -> Option<Value> {
    let [settings @ Value::Array(kind, entries)] = reply.body.as_slice() else {
        return None;
    };

    if profile::Profile::parse(settings)?.uuid != uuid {
        return None;
    }

    let key = profile::identity_key(setting)?;
    let mut entries = entries.clone();
    let properties = entries.iter_mut().find_map(|entry| match entry {
        Value::Entry(name, properties) if profile::string(name) == Some(setting) => {
            Some(properties)
        }
        _ => None,
    })?;
    let mut values = properties
        .as_dict_sv()
        .ok()?
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();

    if setting == profile::VPN {
        let mut data = values
            .get("data")
            .and_then(profile::strings)
            .unwrap_or_default();
        data.insert(key, identity);
        let data = profile::dict_ss(
            data.into_iter()
                .map(|(key, value)| (key.into(), value.into())),
        );
        values.insert("data".into(), data);
    } else {
        values.insert(key.into(), Value::String(identity.into()));
    }

    **properties = Value::dict_sv(values);

    Some(Value::Array(kind.clone(), entries))
}

#[cfg(test)]
mod tests;
