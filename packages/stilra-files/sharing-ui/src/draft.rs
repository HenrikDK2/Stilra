//! Who has access and the share this popover would write.
use super::{Access, Action, Availability, Export, Person, Sharing};

impl Sharing {
    /// Everyone with access, by account, in the order they were added.
    pub(super) fn members(&self) -> Vec<(String, Access)> {
        let Some(export) = self.export() else {
            return self.draft.clone();
        };
        let mut list: Vec<_> = export
            .readers
            .iter()
            .map(|a| (a.clone(), Access::ReadOnly))
            .chain(
                export
                    .writers
                    .iter()
                    .map(|a| (a.clone(), Access::ReadWrite)),
            )
            .collect();
        let order = |account: &String| {
            self.people()
                .iter()
                .position(|p| &p.account == account)
                .unwrap_or(usize::MAX)
        };
        list.sort_by_key(|(account, _)| order(account));
        list
    }

    pub(super) fn people(&self) -> &[Person] {
        self.status.as_ref().map_or(&[], |s| &s.people.people)
    }

    pub(super) fn person(&self, account: &str) -> Option<&Person> {
        self.people().iter().find(|p| p.account == account)
    }

    pub(super) fn display<'a>(&'a self, account: &'a str) -> &'a str {
        self.person(account).map_or(account, |p| p.name.as_str())
    }

    pub(super) fn availability(&self) -> Availability {
        self.export()
            .map_or_else(|| self.available.clone(), |e| e.available.clone())
    }

    /// This folder's export with `members` and `available`.
    pub(super) fn draft_export(
        &self,
        members: &[(String, Access)],
        available: Availability,
    ) -> Option<Export> {
        let status = self.status.as_ref()?;
        let pick = |level| {
            members
                .iter()
                .filter(|(_, access)| *access == level)
                .map(|(account, _)| account.clone())
                .collect()
        };
        Some(Export {
            owner: status.owner.clone(),
            name: self.share_name()?.into(),
            path: self.path.clone(),
            readers: pick(Access::ReadOnly),
            writers: pick(Access::ReadWrite),
            available,
        })
    }

    pub(super) fn update(&self, after: Option<Export>) -> Action {
        Action::Apply {
            before: self.export().cloned().map(Box::new),
            after: after.map(Box::new),
        }
    }

    /// Replace the members of a shared folder, or the draft before sharing.
    pub(super) fn set_members(&mut self, members: Vec<(String, Access)>) -> Option<Action> {
        if !self.shared() {
            self.draft = members;
            return None;
        }
        let after = self.draft_export(&members, self.availability())?;
        Some(self.update(Some(after)))
    }
}
