use super::{
    FAILED, Get, Job, KEYRING_TIMEOUT_NS, NO_SECRETS, Operation, Request, SecretAgent, Secrets,
    Store, profile,
};

use std::io;

impl SecretAgent {
    /// The request being answered. Call only while there is one.
    pub(super) fn job(&mut self) -> &mut Job {
        self.active.as_mut().expect("a request is active")
    }

    /// The read request being answered. Call only while there is one.
    pub(super) fn read(&mut self) -> &mut Get {
        self.active_get().expect("a read request is active")
    }

    /// NetworkManager's bus name. Requests, updates and restarts end when it leaves the bus.
    pub(super) fn service(&self) -> &str {
        self.owner.as_deref().expect("NetworkManager is on the bus")
    }

    pub(super) fn start_next(&mut self) -> io::Result<()> {
        while self.active.is_none() {
            let Some(mut job) = self.queue.pop_front() else {
                break;
            };

            let operation = match &mut job.request {
                Request::Get(get) => (!get.fresh).then(|| Operation::Read {
                    setting: get.setting.clone(),
                    interactive: get.interactive,
                }),
                Request::Change(operation) => operation.take(),
            };

            self.prompt_id = self.prompt_id.wrapping_add(1);
            self.active = Some(job);

            match operation {
                Some(operation) => self.start_store(operation)?,
                None => self.storage_done(Some(Secrets::new()))?,
            }
        }

        Ok(())
    }

    fn start_store(&mut self, operation: Operation) -> io::Result<()> {
        let uuid = self.job().uuid.clone();

        match Store::new(uuid, operation, self.exchange) {
            Ok(store) => {
                self.store = Some(store);
                self.timer.set(KEYRING_TIMEOUT_NS)?;
            }
            Err(_) => self.storage_done(None)?,
        }

        Ok(())
    }

    pub(super) fn clear_dialog(&mut self) -> io::Result<()> {
        if self.dialog.take().is_some() {
            self.timer.set(0)?;
        }

        Ok(())
    }

    pub(super) fn dialog_ready(&mut self) -> io::Result<()> {
        let Some(dialog) = &mut self.dialog else {
            return Ok(());
        };

        let Some(Job {
            request: Request::Get(get),
            ..
        }) = &mut self.active
        else {
            unreachable!("only a read request opens a dialog");
        };

        match dialog.ready(get.fresh) {
            Ok(None) => return Ok(()),
            Ok(Some(fields)) => {
                get.fields.set_dialog_fields(fields.required, &get.hints);

                for (key, value) in fields.values {
                    get.values.entry(key).or_insert(value);
                }

                get.challenge = fields.challenge;
            }
            Err(_) => {
                self.clear_dialog()?;

                return self.finish_error(NO_SECRETS, "OpenVPN authentication helper failed");
            }
        }

        self.clear_dialog()?;

        self.finish_or_prompt()
    }

    pub(super) fn clear_store(&mut self) -> io::Result<()> {
        if self.store.take().is_some() {
            self.timer.set(0)?;
        }

        Ok(())
    }

    pub(super) fn storage_done(&mut self, values: Option<Secrets>) -> io::Result<()> {
        self.clear_store()?;
        let Some(job) = &mut self.active else {
            return Ok(());
        };

        match &mut job.request {
            Request::Get(get) => {
                if let Some(answers) = get.saving.take() {
                    get.values.extend(answers);
                    return self.finish_get();
                }

                let stored = profile::identity_key(&get.setting)
                    .zip(values.as_ref())
                    .and_then(|(key, values)| values.get(key))
                    .filter(|identity| !identity.is_empty() && get.identity.as_deref() == Some(""))
                    .map(|value| value.to_string());

                if let Some(values) = values {
                    for (key, value) in values {
                        if !value.is_empty() && get.fields.accepts_storage(&get.setting, &key) {
                            get.values.entry(key).or_insert(value);
                        }
                    }
                }

                match stored {
                    Some(identity) => self.restore_identity(identity)?,
                    None => self.after_storage()?,
                }
            }
            Request::Change(_) if values.is_none() => {
                self.finish_error(FAILED, "Could not update Secret Service")?;
            }
            Request::Change(_) => {
                let job = self.active.take().expect("matched above");
                self.bus.send(job.calls[0].reply(vec![]))?;
            }
        }

        Ok(())
    }

    /// Continue a read request once keyring values and the profile identity are settled.
    pub(super) fn after_storage(&mut self) -> io::Result<()> {
        let Job {
            uuid,
            name,
            request: Request::Get(get),
            ..
        } = self.job()
        else {
            unreachable!("only a read request waits for storage");
        };

        let Some(openvpn) = get.openvpn.take() else {
            return self.finish_or_prompt();
        };

        match openvpn.start(uuid, name, &get.hints, &get.values, get.flags) {
            Ok(dialog) => {
                self.dialog = Some(dialog);
                self.timer.set(KEYRING_TIMEOUT_NS)
            }
            Err(_) => self.finish_error(NO_SECRETS, "Could not start OpenVPN auth dialog"),
        }
    }

    fn finish_or_prompt(&mut self) -> io::Result<()> {
        let get = self.read();
        let missing = get.fields.has_missing(&get.values);
        let identity_needed = get.prompt_identity() == Some("");

        if !missing && !identity_needed && !get.values.is_empty() {
            self.finish_get()?;
        } else if !get.interactive || (!missing && !identity_needed) {
            self.finish_error(NO_SECRETS, "No secrets available")?;
        }

        Ok(())
    }

    pub(super) fn accept_answers(&mut self, answers: Secrets, remember: bool) -> io::Result<()> {
        let get = self.read();
        let mut entries: Vec<_> = answers
            .iter()
            .filter(|(key, _)| remember && get.fields.persist(key))
            .map(|(key, value)| (get.setting.clone(), key.clone(), value.clone()))
            .collect();

        // A profile regenerated at boot can lose its identity. Keep the identity
        // beside the remembered secrets so the next request restores it.
        if let Some((key, identity)) = profile::identity_key(&get.setting).zip(
            get.identity
                .as_deref()
                .filter(|identity| !identity.is_empty()),
        ) && !entries.is_empty()
        {
            entries.push((get.setting.clone(), key.into(), identity.into()));
        }

        if entries.is_empty() {
            get.values.extend(answers);
            self.finish_get()
        } else {
            get.saving = Some(answers);
            self.start_store(Operation::Save(entries.into()))
        }
    }

    fn finish_get(&mut self) -> io::Result<()> {
        let Some(Job {
            calls,
            uuid,
            request: Request::Get(get),
            ..
        }) = self.active.take()
        else {
            unreachable!("only a read request is answered with secrets");
        };

        let get = *get;

        let restart = get.restart.map(|activation| {
            super::restart::Restart::new(
                activation,
                uuid,
                get.path,
                get.setting.clone(),
                get.identity,
                get.values.clone(),
            )
        });

        for call in calls {
            let reply = profile::reply(get.setting.clone(), get.values.clone());
            self.bus.send(call.reply(reply))?;
        }

        if let Some(restart) = restart {
            self.restart_activation(restart)?;
        }

        Ok(())
    }

    pub(super) fn finish_error(&mut self, name: &str, message: &str) -> io::Result<()> {
        for call in self.active.take().into_iter().flat_map(|job| job.calls) {
            self.bus.send(call.error(name, message))?;
        }

        Ok(())
    }
}
