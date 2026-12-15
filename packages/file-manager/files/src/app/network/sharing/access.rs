use super::*;

impl Sharing {
    fn managed_export(&self) -> Option<&Export> {
        match self.share() {
            Some(Share::Managed(row)) => Some(row),
            _ => None,
        }
    }

    pub(super) fn sync_people(&mut self) {
        self.accounts.clear();
        if let Some(status) = &self.status
            && status.blocked_at.is_none()
            && self.people.len() < Export::MAX_PEOPLE
        {
            self.accounts.extend(
                status
                    .accounts
                    .iter()
                    .filter(|name| !self.people.iter().any(|(person, _)| person == *name))
                    .cloned(),
            );
        }
        self.scroll.set_count(self.people.len());
        self.person = self.person.min(self.people.len().saturating_sub(1));
        self.scroll.jump_to_row(self.person.saturating_sub(1));
    }

    fn changed(&self) -> bool {
        match self.share() {
            Some(Share::Managed(row)) => {
                row.name != self.name.value()
                    || row.readers.len() + row.writers.len() != self.people.len()
                    || self.people.iter().any(|(name, access)| {
                        let group = if *access == Access::ReadOnly {
                            &row.readers
                        } else {
                            &row.writers
                        };
                        !group.contains(name)
                    })
            }
            Some(Share::Usershare(s)) => {
                s.can_edit()
                    && (s.name != self.name.value()
                        || s.access.is_some_and(|access| access != self.access))
            }
            None => true,
            Some(Share::Configured(_)) => false,
        }
    }

    pub(super) fn can_stop(&self) -> bool {
        matches!(self.share(), Some(Share::Managed(_)))
            || matches!(self.share(),Some(Share::Usershare(s)) if s.can_stop())
    }
    pub(super) fn stop_action(&self) -> Option<Action> {
        match self.share()? {
            Share::Managed(row) => Some(Action::Apply {
                before: Some(row.clone()),
                after: None,
            }),
            Share::Usershare(s) if s.can_stop() => Some(Action::Stop(s.name.clone())),
            _ => None,
        }
    }

    pub(super) fn save_action(&self) -> Option<Action> {
        let name = self.name.value().to_owned();
        if self.page == Page::Legacy {
            return match self.share() {
                Some(Share::Usershare(s)) if s.can_edit() => Some(Action::Edit {
                    original: s.clone(),
                    name,
                    access: s.access.filter(|a| *a != self.access).map(|_| self.access),
                }),
                None => Some(Action::Create(name, self.access)),
                _ => None,
            };
        }
        let status = self.status.as_ref().filter(|s| s.managed)?;
        let mut row = Export {
            owner: status.owner.clone(),
            name,
            path: self.path.clone(),
            readers: vec![],
            writers: vec![],
            available: Default::default(),
        };
        for (person, level) in &self.people {
            let level = if self.page == Page::Ready {
                self.access
            } else {
                *level
            };
            if level == Access::ReadOnly {
                row.readers.push(person.clone());
            } else {
                row.writers.push(person.clone());
            }
        }
        row.valid().then(|| Action::Apply {
            before: self.managed_export().cloned(),
            after: Some(row),
        })
    }

    pub(super) fn choice_count(&self) -> usize {
        if self.page == Page::AddPerson {
            return self.accounts.len();
        }
        if self.page == Page::Managed && self.person != 0 {
            3
        } else {
            2
        }
    }
    pub(super) fn selected(&self) -> usize {
        if self.page == Page::AddPerson {
            return self.account;
        }
        let level = if self.page == Page::Managed {
            self.people[self.person].1
        } else {
            self.access
        };
        usize::from(level == Access::ReadWrite)
    }
    pub(super) fn choose(&mut self, index: usize) {
        self.choice = None;
        if index >= self.choice_count() {
            return;
        }
        if self.page == Page::AddPerson {
            self.account = index;
            return;
        }
        let access = if index == 0 {
            Access::ReadOnly
        } else {
            Access::ReadWrite
        };
        if self.page != Page::Managed {
            self.access = access;
        } else if index == 2 {
            self.show(Page::Revoke, Secondary);
            self.focus.key(monotonic_ns());
        } else {
            self.people[self.person].1 = access;
        }
    }

    pub(super) fn segmented(&self) -> bool {
        self.page == Page::AddPerson
            || self.page == Page::Legacy
                && !matches!(self.share(),Some(Share::Usershare(s)) if s.access.is_none())
    }

    pub(super) fn enabled(&self, control: Control) -> bool {
        if let Some(action) = &self.pending {
            return matches!(action, Action::Inspect) && control == Secondary;
        }
        let edit = matches!(self.page, Page::Managed | Page::Legacy);
        match control {
            Name => edit,
            Address => {
                (!edit || self.invalid().is_none())
                    && matches!(
                        self.page,
                        Page::Managed
                            | Page::Legacy
                            | Page::Restricted
                            | Page::NameConflict
                            | Page::Transfer
                            | Page::Setup
                            | Page::Conflict
                    )
                    && (self.share().is_some() || self.page == Page::NameConflict)
                    && self.address().is_some()
            }
            Password => self.page == Page::Managed,
            Add => self.page == Page::Managed && !self.accounts.is_empty(),
            Account => self.page == Page::AddPerson,
            Read | Write => self.segmented(),
            Person => matches!(self.page, Page::Managed | Page::Ready | Page::Transfer),
            Enable => {
                self.page == Page::Setup
                    || self.page == Page::Failure && self.failure == Some(Error::Setup)
            }
            Remove => matches!(self.page, Page::Setup | Page::Conflict) && self.transfer.is_some(),
            Extra => {
                matches!(self.page, Page::Conflict | Page::Ready)
                    || matches!(self.page, Page::Managed | Page::Restricted | Page::Legacy)
                        && self.can_stop()
            }
            Secondary => self.page != Page::Restricted,
            Primary if edit => self.invalid().is_none() && self.changed(),
            Primary => self.page != Page::Checking,
        }
    }
}
