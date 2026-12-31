use super::*;

impl Sharing {
    /// Apply a reply; returns the follow-up to send, if any.
    pub fn receive(&mut self, action: &Action, result: Result<Status, Error>) -> Option<Action> {
        self.pending = None;
        let first = self.status.is_none();
        let mut status = match result {
            Ok(status) => status,
            Err(error) => {
                self.then = None;
                if self.status.is_none() {
                    self.failure = Some(error);
                }
                self.error = Some(error);
                self.settle_focus();
                return None;
            }
        };
        self.failure = None;
        self.error = None;
        let issued = status.issued.take();
        self.status = Some(status);
        self.adopt_invited();
        if first && self.shared() {
            // Opened on a share that already exists: nothing to animate.
            self.reveal = 1.;
        }
        let mut follow = self.then.take();
        if std::mem::take(&mut self.reread) && follow.is_none() {
            follow = Some(Action::Inspect);
        }
        if let Some(issued) = issued {
            let account = issued.account.clone();
            self.issued = Some(issued);
            if matches!(action, Action::People(Change::Add(_))) {
                follow = self.added(account).or(follow);
            }
        }
        if let Some(account) = &self.page
            && self.person(account).is_none()
        {
            self.page = None;
        }
        if first || matches!(action, Action::Apply { .. }) {
            self.settle_focus();
        }
        follow
    }

    /// People invited for this folder before it is shared stay listed until
    /// it is, even across popovers; forgotten ones leave the draft.
    pub(crate) fn adopt_invited(&mut self) {
        if self.shared() {
            return;
        }
        let mut draft = std::mem::take(&mut self.draft);
        let folder = self.path.to_str();
        let people = self.people();
        draft.retain(|(account, _)| people.iter().any(|p| &p.account == account));
        // The helper keeps each invited person's permission.
        let invited = people
            .iter()
            .filter(|p| folder.is_some() && p.pending.as_deref() == folder);
        for person in invited {
            let access = super::access(person.permission);
            match draft.iter_mut().find(|(a, _)| *a == person.account) {
                Some((_, current)) => *current = access,
                None => draft.push((person.account.clone(), access)),
            }
        }
        self.draft = draft;
    }
}
