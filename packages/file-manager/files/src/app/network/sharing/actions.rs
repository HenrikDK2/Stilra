use super::{input::Effect, *};

impl Sharing {
    pub(super) fn cancel(&mut self) -> Option<Effect> {
        if self.choice.take().is_some()
            || self
                .pending
                .as_ref()
                .is_some_and(|a| !matches!(a, Action::Inspect))
        {
            return None;
        }
        match self.page {
            Page::Stop => {
                let page = match self.share() {
                    Some(Share::Managed(_)) => Page::Managed,
                    Some(Share::Usershare(s)) if s.can_edit() => Page::Legacy,
                    _ => Page::Restricted,
                };
                self.show(page, Extra);
            }
            Page::Revoke => self.show(Page::Managed, Person),
            Page::AddPerson => self.show(Page::Managed, Add),
            Page::Setup if self.share().is_some() => self.show(Page::Transfer, Primary),
            _ => return Some(Effect::Close),
        }
        None
    }

    pub(super) fn copy_value(&self, control: Control) -> Option<String> {
        match control {
            Address => self.address(),
            Enable => Some(ENABLE.into()),
            Remove => Some(format!(
                "services.samba.settings.\"{}\"",
                self.transfer.as_ref()?
            )),
            _ => None,
        }
    }

    pub(super) fn activate(&mut self, control: Control) -> Option<Effect> {
        if !self.enabled(control) {
            return None;
        }
        match control {
            Name => {}
            Address | Enable | Remove => {
                return Some(Effect::Copy(control, self.copy_value(control)?));
            }
            Password => {
                let status = self.status.as_ref()?;
                self.password = Some(Box::new(password::Password::new(
                    status.owner.clone(),
                    &status.host,
                )));
                self.reset_focus(Password);
            }
            Add => {
                self.account = 0;
                self.access = Access::ReadOnly;
                self.show(Page::AddPerson, Account);
            }
            Person => {
                if self.page == Page::Managed
                    && !(0..=44).contains(&self.scroll.row_top(self.person))
                {
                    self.scroll.jump_to_row(self.person.saturating_sub(1));
                }
                self.choice = Some(self.selected());
            }
            Account => {
                self.dropdown.set_count(self.accounts.len());
                self.dropdown.window_mut().jump_to_row(self.account);
                self.choice = Some(self.account);
            }
            Read => self.access = Access::ReadOnly,
            Write => self.access = Access::ReadWrite,
            Secondary => return self.cancel(),
            Extra if matches!(self.page, Page::Ready | Page::Conflict) => {
                self.show(Page::Setup, Primary)
            }
            Extra => {
                self.show(Page::Stop, Secondary);
                self.focus.key(monotonic_ns());
            }
            Primary => return self.submit(),
        }
        None
    }

    fn submit(&mut self) -> Option<Effect> {
        match self.page {
            Page::Legacy | Page::Managed | Page::Ready => {
                return Some(Effect::Submit(Box::new(self.save_action()?)));
            }
            Page::Stop => return Some(Effect::Submit(Box::new(self.stop_action()?))),
            Page::Checking => {}
            Page::Restricted => return Some(Effect::Close),
            Page::Setup | Page::Conflict | Page::Failure => {
                return Some(Effect::Submit(Box::new(Action::Inspect)));
            }
            Page::Transfer => self.show(Page::Setup, Primary),
            Page::NameConflict => {
                self.transfer = None;
                self.people[0].1 = self.access;
                self.name.select_all();
                self.show(Page::Managed, Name);
            }
            Page::AddPerson | Page::Revoke => {
                if self.page == Page::AddPerson {
                    self.person = self.people.len();
                    self.people
                        .push((self.accounts.get(self.account)?.clone(), self.access));
                } else if self.person != 0 {
                    self.people.remove(self.person);
                }
                self.sync_people();
                self.show(Page::Managed, Person);
            }
        }
        None
    }
}
