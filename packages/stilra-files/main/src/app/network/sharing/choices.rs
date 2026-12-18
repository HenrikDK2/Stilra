//! What each control does. Changes return an action for the worker; the
//! popover only reflects the state the helper reports back.
use super::{
    Access, Action, Availability, Change, Focus, Line, Opened, Popup, Question, Sharing,
    menus::Choice,
};
use stilra_app::ui::{TextEdit, widgets::Menu};

pub(super) enum Effect {
    Close,
    Copy(usize, String),
    Submit(Box<Action>),
}

fn people(change: Change) -> Option<Effect> {
    Some(Effect::Submit(Box::new(Action::People(change))))
}

impl Sharing {
    pub(super) fn create(&self) -> Option<Action> {
        let after = self.draft_export(&self.draft, self.available.clone())?;
        Some(Action::Apply {
            before: None,
            after: Some(Box::new(after)),
        })
    }

    /// Opens the share to a network that isn't known to be private.
    /// Unknown networks count as not private.
    pub(super) fn risky(&self, available: &Availability) -> bool {
        match available {
            Availability::All => true,
            Availability::Only(network) => !self.private_network(network),
            Availability::Private => false,
        }
    }

    fn ask(&mut self, question: Question) -> Option<Effect> {
        self.popup = None;
        self.question = Some(question);
        self.settle_focus();
        None
    }

    pub(super) fn toggle(&mut self) -> Option<Effect> {
        if self.pending.is_some() || self.refusal().is_some() || self.status.is_none() {
            return None;
        }
        if self.shared() {
            return self.ask(Question::Stop);
        }
        let unknown = self
            .here
            .as_ref()
            .is_some_and(|h| !self.trusted(&h.network));
        if unknown && !self.declined && self.available == Availability::Private {
            return self.ask(Question::Ask);
        }
        // The choice was made on earlier rows; check it against the latest.
        if self.risky(&self.available) && self.confirmed.as_ref() != Some(&self.available) {
            self.risk_from = super::RiskFrom::Apply;
            return self.ask(Question::Risk(self.available.clone()));
        }
        self.create().map(|a| Effect::Submit(Box::new(a)))
    }

    /// Footer answers: Cancel (`false`) or the question's action.
    pub(super) fn answer(&mut self, accept: bool) -> Option<Effect> {
        let question = self.question.take()?;
        let applying = std::mem::take(&mut self.risk_from) == super::RiskFrom::Apply;
        self.settle_focus();
        let here = self.here.clone();
        match question {
            Question::Stop if accept => Some(Effect::Submit(Box::new(self.update(None)))),
            Question::Ask if accept => {
                let here = here?;
                self.then = self.create();
                people(Change::Trust(here.network, here.name))
            }
            Question::Ask => {
                self.declined = true;
                self.create().map(|a| Effect::Submit(Box::new(a)))
            }
            Question::Risk(available) if accept => {
                self.confirmed = Some(available.clone());
                let effect = self.make_available(available);
                if applying && !self.shared() {
                    return self.create().map(|a| Effect::Submit(Box::new(a)));
                }
                effect
            }
            Question::Trust if accept => {
                let here = here?;
                people(Change::Trust(here.network, here.name))
            }
            _ => None,
        }
    }

    fn make_available(&mut self, available: Availability) -> Option<Effect> {
        if !self.shared() {
            self.available = available;
            return None;
        }
        let after = self.draft_export(&self.members(), available)?;
        Some(Effect::Submit(Box::new(self.update(Some(after)))))
    }

    fn open(&mut self, kind: Opened, line: usize) -> Option<Effect> {
        self.popup = Some(Popup {
            kind,
            line,
            menu: Menu::popup(),
        });
        None
    }

    pub(super) fn activate_line(&mut self, index: usize) -> Option<Effect> {
        if self.pending.is_some() {
            return None;
        }
        if self.hidden(index) {
            return None;
        }
        self.focus = Focus::Line(index);
        match self.lines().get(index)?.clone() {
            Line::Property(_, _, value)
            | Line::Network(_, value)
            | Line::Account(value)
            | Line::Secret(value) => Some(Effect::Copy(index, value)),
            Line::Available(_) => self.open(Opened::Available, index),
            Line::Here(..) => self.open(Opened::Here, index),
            Line::Person { account, .. } => self.open(Opened::Person(account), index),
            Line::Device {
                account,
                device,
                waiting,
                ..
            } => self.open(Opened::Device(account, device, waiting), index),
            Line::Banned(device, ..) => self.open(Opened::Banned(device), index),
            Line::Add => {
                self.name = Some(TextEdit::new(String::new(), 0));
                self.settle_focus();
                None
            }
            Line::Retry => people(Change::Retry),
            Line::Field => self.add_person(),
            Line::Disclosure(open) => {
                self.details = !open;
                None
            }
            Line::Back(_) => {
                self.page = None;
                self.settle_focus();
                None
            }
            _ => None,
        }
    }

    fn add_person(&mut self) -> Option<Effect> {
        let name = self.name.as_ref()?.value().trim().to_owned();
        if !files_ops::devices::sharing::valid_person(&name) {
            return None;
        }
        people(Change::Add(name))
    }

    pub(super) fn choose(&mut self, kind: Opened, choice: Choice) -> Option<Effect> {
        self.popup = None;
        let account = match &kind {
            Opened::Person(account) | Opened::Device(account, ..) => account.clone(),
            _ => String::new(),
        };
        match choice {
            Choice::Available(available) if available == self.availability() => None,
            Choice::Available(available) => {
                if self.risky(&available) {
                    return self.ask(Question::Risk(available));
                }
                self.make_available(available)
            }
            Choice::Access(level) if !self.shared() && self.invited(&account) => {
                people(Change::Permit(account, super::permission(level)))
            }
            Choice::Access(level) => {
                let mut members = self.members();
                members
                    .iter_mut()
                    .filter(|(a, _)| *a == account)
                    .for_each(|(_, access)| *access = level);
                self.set_members(members)
                    .map(|a| Effect::Submit(Box::new(a)))
            }
            Choice::Allow(device) => people(Change::Allow(account, device)),
            Choice::Block(device) => people(Change::Ban(device)),
            Choice::Devices => {
                self.page = Some(account);
                self.settle_focus();
                None
            }
            Choice::Renew => people(Change::Renew(account)),
            Choice::Remove => self.remove(account),
            Choice::Unblock => people(Change::Enable(account)),
            Choice::Unpin(device) => people(Change::Unpin(account, device)),
            Choice::Unban(device) => people(Change::Unban(device)),
            Choice::Private(true) if !self.here_trusted() => self.ask(Question::Trust),
            Choice::Private(false) if self.here_trusted() => {
                people(Change::Untrust(self.here.as_ref()?.network.clone()))
            }
            _ => None,
        }
    }

    /// Invited for this folder before it was shared.
    fn invited(&self, account: &str) -> bool {
        let folder = self.path.to_str();
        self.person(account)
            .is_some_and(|p| folder.is_some() && p.pending.as_deref() == folder)
    }

    fn here_trusted(&self) -> bool {
        self.here.as_ref().is_some_and(|h| self.trusted(&h.network))
    }

    /// Take the person off this share, then forget their account.
    fn remove(&mut self, account: String) -> Option<Effect> {
        if self.issued.as_ref().is_some_and(|i| i.account == account) {
            self.issued = None;
        }
        let mut members = self.members();
        members.retain(|(a, _)| *a != account);
        let forget = Action::People(Change::Forget(account));
        match self.set_members(members) {
            Some(update) => {
                self.then = Some(forget);
                Some(Effect::Submit(Box::new(update)))
            }
            None => Some(Effect::Submit(Box::new(forget))),
        }
    }

    /// A person just added: on the share now, or listed until it is shared.
    pub(super) fn added(&mut self, account: String) -> Option<Action> {
        self.name = None;
        let mut members = self.members();
        if members.iter().any(|(a, _)| *a == account) {
            return None;
        }
        members.push((account, Access::ReadOnly));
        self.set_members(members)
    }
}
