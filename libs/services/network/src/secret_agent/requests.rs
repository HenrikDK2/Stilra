use super::{
    FAILED, Job, KEYRING_TIMEOUT_NS, NO_SECRETS, Operation, Request, SecretAgent, Secrets, Store,
    profile,
};

use std::io;

impl SecretAgent {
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
        let uuid = self.active.as_ref().unwrap().uuid.clone();

        match Store::new(uuid, operation) {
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

        let Request::Get(get) = &mut self.active.as_mut().unwrap().request else {
            unreachable!();
        };

        match dialog.ready(get.fresh) {
            Ok(None) => return Ok(()),
            Ok(Some(fields)) => {
                get.fields.set_dialog_fields(fields.required);

                for (key, value) in fields.values {
                    get.values.entry(key).or_insert(value);
                }

                get.challenge = fields.challenge;
                get.echo_challenge = fields.echo_challenge;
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
                if let Some(values) = values {
                    get.values.extend(values.into_iter().filter(|(key, value)| {
                        !value.is_empty() && get.fields.accepts_storage(&get.setting, key)
                    }));
                }

                if let Some(mut openvpn) = get.openvpn.take() {
                    if !get.fresh {
                        let supplied = std::mem::take(&mut openvpn.supplied);
                        get.values
                            .extend(supplied.into_iter().filter(|(key, value)| {
                                !value.is_empty() && key != super::openvpn::RESPONSE
                            }));
                    }

                    match openvpn.start(&job.uuid, &job.name, &get.hints, &get.values, get.flags) {
                        Ok(dialog) => {
                            self.dialog = Some(dialog);
                            self.timer.set(KEYRING_TIMEOUT_NS)?;
                        }
                        Err(_) => {
                            self.finish_error(NO_SECRETS, "Could not start OpenVPN auth dialog")?;
                        }
                    }
                } else {
                    self.finish_or_prompt()?;
                }
            }
            Request::Change(_) if values.is_none() => {
                self.finish_error(FAILED, "Could not update Secret Service")?;
            }
            Request::Change(_) => {
                let job = self.active.take().unwrap();
                self.bus.send(job.calls[0].reply(vec![]))?;
            }
        }

        Ok(())
    }

    fn finish_or_prompt(&mut self) -> io::Result<()> {
        let Request::Get(get) = &self.active.as_ref().unwrap().request else {
            unreachable!();
        };

        if get.fields.missing(&get.values).is_none() && !get.values.is_empty() {
            self.finish_get()?;
        } else if !get.interactive || get.fields.missing(&get.values).is_none() {
            self.finish_error(NO_SECRETS, "No secrets available")?;
        }

        Ok(())
    }

    pub(super) fn save_answer(&mut self) -> io::Result<()> {
        let Job {
            request: Request::Get(get),
            ..
        } = self.active.as_ref().unwrap()
        else {
            unreachable!();
        };

        let entries: Vec<_> = get
            .entered
            .iter()
            .filter(|key| get.fields.persist(key))
            .map(|key| (get.setting.clone(), key.clone(), get.values[key].clone()))
            .collect();

        if entries.is_empty() {
            self.finish_get()
        } else {
            self.start_store(Operation::Save(entries.into()))
        }
    }

    fn finish_get(&mut self) -> io::Result<()> {
        let job = self.active.take().unwrap();
        let Request::Get(get) = job.request else {
            unreachable!();
        };

        let reply = profile::reply(get.setting, get.values);

        for call in job.calls {
            self.bus.send(call.reply(reply.clone()))?;
        }

        Ok(())
    }

    pub(super) fn finish_error(&mut self, name: &str, message: &str) -> io::Result<()> {
        let job = self.active.take().unwrap();

        for call in job.calls {
            self.bus.send(call.error(name, message))?;
        }

        Ok(())
    }
}
