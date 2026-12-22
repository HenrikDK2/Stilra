use super::{Get, Job, Request, SecretAgent, Secrets, USER_CANCELED, profile};
use std::io;

impl Get {
    pub(super) fn prompt_identity(&self) -> Option<&str> {
        let key = profile::identity_key(&self.setting)?;
        let requested = self
            .hints
            .iter()
            .any(|hint| profile::string(hint) == Some(key));
        let password = self
            .fields
            .missing_fields(&self.values)
            .any(|field| field.key == "password");

        self.identity.as_deref().filter(|identity| {
            requested || identity.is_empty() || (password && self.challenge.is_none())
        })
    }
}

impl Job {
    fn prompt(&self, id: u64) -> Option<Prompt<'_>> {
        let Request::Get(get) = &self.request else {
            return None;
        };

        if get
            .identity_update
            .as_ref()
            .is_some_and(|update| update.restoring())
        {
            return None;
        }

        if !get.fields.has_missing(&get.values) && get.prompt_identity().is_none() {
            return None;
        }

        Some(Prompt {
            id,
            connection: &self.name,
            setting: &get.setting,
            identity: get.prompt_identity(),
            challenge: get.challenge.as_deref(),
            busy: get.identity_update.is_some() || get.saving.is_some(),
            error: get.error,
            get,
        })
    }
}

/// Credentials requested together by NetworkManager.
/// ```no_run
/// # fn example(agent: &stilra_network::secret_agent::SecretAgent) {
/// if let Some(prompt) = agent.prompt() {
///     println!("{} requires {} secret fields", prompt.connection, prompt.fields().count());
/// }
/// # }
/// ```
pub struct Prompt<'a> {
    /// Changes when a different request takes focus.
    pub id: u64,
    pub connection: &'a str,
    pub setting: &'a str,
    pub identity: Option<&'a str>,
    /// OpenVPN's text for the current challenge.
    pub challenge: Option<&'a str>,
    pub busy: bool,
    pub error: Option<&'static str>,
    get: &'a Get,
}

impl Prompt<'_> {
    /// Secret field labels and whether to echo the answer, in form order.
    pub fn fields(&self) -> impl Iterator<Item = (&str, bool)> {
        self.get
            .fields
            .missing_fields(&self.get.values)
            .map(|field| (field.label.as_str(), field.echo))
    }

    /// Whether any requested secret can be saved by this agent.
    pub fn can_remember(&self) -> bool {
        self.get
            .fields
            .missing_fields(&self.get.values)
            .any(|field| self.get.fields.persist(&field.key))
    }

    /// VPN certificate unlock with no other missing secrets.
    pub fn certificate_only(&self) -> bool {
        let mut fields = self.get.fields.missing_fields(&self.get.values);
        self.setting == profile::VPN
            && fields.next().is_some_and(|field| field.key == "cert-pass")
            && fields.next().is_none()
    }
}

impl SecretAgent {
    pub fn prompt(&self) -> Option<Prompt<'_>> {
        if self.dialog.is_some()
            || (self.store.is_some()
                && self.active.as_ref().is_none_or(
                    |job| !matches!(&job.request, Request::Get(get) if get.saving.is_some()),
                ))
        {
            return None;
        }

        self.active.as_ref()?.prompt(self.prompt_id)
    }

    /// Submit all form fields in the order returned by [Prompt::fields].
    pub fn answer(
        &mut self,
        identity: Option<&str>,
        answers: &[&str],
        remember: bool,
    ) -> io::Result<()> {
        let Some(prompt) = self.prompt() else {
            return Ok(());
        };

        let valid = |value: &str| !value.is_empty() && !value.contains('\0');

        if prompt.busy
            || answers.len() != prompt.fields().count()
            || !answers.iter().all(|answer| valid(answer))
            || identity.is_some() != prompt.identity.is_some()
            || !identity.is_none_or(valid)
        {
            return Ok(());
        }

        let changed = identity.filter(|value| Some(*value) != prompt.identity);
        let entries = prompt
            .get
            .fields
            .missing_fields(&prompt.get.values)
            .zip(answers)
            .map(|(field, answer)| (field.key.clone(), (*answer).into()))
            .collect::<Secrets>();

        if let Some(identity) = changed {
            self.update_identity(identity.into(), entries, remember)?;
        } else {
            self.accept_answers(entries, remember)?;
        }

        self.start_next()?;

        self.arm()
    }

    /// Cancel the visible request, including an outstanding profile authorization.
    pub fn cancel_prompt(&mut self) -> io::Result<()> {
        if self.prompt().is_some() {
            if let Some(get) = self.active_get().filter(|get| get.setting == profile::VPN) {
                let path = get.path.clone();
                self.cancel_vpn_activation(path.clone())?;

                while let Some(index) = self
                    .queue
                    .iter()
                    .position(|job| job.matches(&path, profile::VPN))
                {
                    let job = self.queue.remove(index).expect("found above");

                    for call in job.calls {
                        self.bus
                            .send(call.error(USER_CANCELED, "Canceled by user"))?;
                    }
                }
            }

            self.clear_identity_update()?;
            self.clear_store()?;
            self.finish_error(USER_CANCELED, "Canceled by user")?;
            self.start_next()?;
        }

        self.arm()
    }
}
