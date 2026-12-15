use super::*;

pub(super) enum DialogUpdate {
    Ignore,
    Close,
    Redraw,
}

pub(super) struct ShareReply {
    pub(super) refresh_mounts: bool,
    pub(super) dialog: DialogUpdate,
}

impl Network {
    pub(super) fn finish_password(&mut self, token: u64, result: Result<(), AdminError>) -> bool {
        if token != self.token {
            return false;
        }
        let Some(dialog) = self.active.sharing_mut() else {
            return false;
        };
        let Some(prompt) = &mut dialog.password else {
            return false;
        };
        if let Err(error) = result {
            prompt.failed(match error {
                AdminError::Denied => "Not approved. Check your account and try again.",
                AdminError::Unavailable => "Check the local Samba configuration.",
                _ => "Couldn’t confirm the password change.",
            });
        } else {
            dialog.password = None;
            dialog.reset_focus(Control::Password);
            dialog.password_notice_until = Some(monotonic_ns() + 2_000_000_000);
        }
        true
    }

    pub(super) fn pending_share(
        &mut self,
        token: u64,
        path: &std::path::Path,
        action: &Action,
    ) -> Option<&mut Sharing> {
        if self.token != token {
            return None;
        }
        self.active
            .sharing_mut()
            .filter(|dialog| dialog.path == path && dialog.pending.as_ref() == Some(action))
    }

    pub(super) fn finish_share(
        &mut self,
        token: u64,
        path: &std::path::Path,
        action: &Action,
        result: Result<Status, Error>,
    ) -> ShareReply {
        // Samba may have changed even if confirmation failed or this dialog is gone.
        let refresh_mounts = !matches!(action, Action::Inspect);
        let dialog = match self.pending_share(token, path, action) {
            None => DialogUpdate::Ignore,
            Some(_)
                if matches!(action, Action::Stop(_) | Action::Apply { after: None, .. })
                    && matches!(&result, Ok(status) if status.current.is_none()) =>
            {
                DialogUpdate::Close
            }
            Some(dialog) => {
                dialog.receive(result);
                DialogUpdate::Redraw
            }
        };
        ShareReply {
            refresh_mounts,
            dialog,
        }
    }
}

impl App {
    pub(in crate::app) fn open_sharing(&mut self, path: PathBuf) {
        if !self.prepare_network() {
            return;
        }
        self.network.active = crate::app::network::Active::Sharing(Box::new(Sharing::new(path)));
        self.drop_layout_changed();
        self.request_sharing(Action::Inspect);
    }

    pub(super) fn request_sharing(&mut self, action: Action) {
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        if dialog.pending.is_some() {
            return;
        }
        self.network.token = crate::app::next_token();
        let accepted = self.lanes.share(
            self.network.token,
            dialog.path.clone(),
            action.clone(),
            self.settings.hidden_mounts.clone(),
        );

        dialog.submitted(action, accepted);
        self.invalidate();
        self.refresh_sharing_cursor();
    }

    pub(in crate::app) fn sharing_reply(
        &mut self,
        token: u64,
        path: PathBuf,
        action: Action,
        result: Result<Status, Error>,
    ) {
        let reply = self.network.finish_share(token, &path, &action, result);
        if reply.refresh_mounts {
            self.schedule_mount_refresh();
        }
        match reply.dialog {
            DialogUpdate::Ignore => {}
            DialogUpdate::Close => self.close_network(),
            DialogUpdate::Redraw => {
                self.invalidate();
                self.refresh_sharing_cursor();
            }
        }
    }

    pub(super) fn password_decision(&mut self, decision: Option<password::Decision>) {
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        match decision {
            Some(password::Decision::Cancel) => {
                dialog.password = None;
                dialog.reset_focus(Control::Password);
            }
            Some(password::Decision::Submit(secret)) => {
                self.network.token = crate::app::next_token();
                if !self.lanes.samba_password(self.network.token, secret)
                    && let Some(prompt) = &mut dialog.password
                {
                    prompt.failed("Sharing is busy. Try again.");
                }
            }
            None => {}
        }
        self.refresh_sharing_cursor();
        self.invalidate();
    }

    pub(in crate::app) fn samba_password_reply(
        &mut self,
        token: u64,
        result: Result<(), AdminError>,
    ) {
        if !self.network.finish_password(token, result) {
            return;
        }
        self.refresh_sharing_cursor();
        self.invalidate();
    }

    pub(in crate::app::network) fn sharing_deadline(&mut self, now: u64) -> Option<u64> {
        let dialog = self.network.active.sharing_mut()?;
        let expired = dialog
            .password_notice_until
            .take_if(|until| *until <= now)
            .is_some();
        let copied = dialog.copied.expire(now);
        let deadline = dialog
            .copied
            .deadline()
            .into_iter()
            .chain(dialog.password_notice_until)
            .min();
        if expired || copied {
            self.invalidate();
        }
        deadline
    }
}

impl Sharing {
    pub(super) fn submitted(&mut self, action: Action, accepted: bool) {
        if accepted {
            self.pending = Some(action);
            self.reset_focus(Secondary);
        } else {
            self.receive(Err(Error::Failed));
        }
    }
    pub(super) fn receive(&mut self, result: Result<Status, Error>) {
        self.pending = None;
        self.failure = None;
        match result {
            Ok(status) => self.inspected(status),
            Err(Error::Conflict | Error::Admin(AdminError::Conflict))
                if self.page == Page::Ready =>
            {
                self.conflict = Some(self.name.value().to_owned());
                self.show(Page::NameConflict, Primary);
            }
            Err(Error::Conflict | Error::InvalidName | Error::Admin(AdminError::Conflict))
                if matches!(self.page, Page::Managed | Page::Legacy) =>
            {
                self.conflict = Some(self.name.value().to_owned());
                self.reset_focus(Name);
            }
            Err(error) => {
                self.status = None;
                self.failure = Some(error);
                self.show(Page::Failure, Primary);
            }
        }
    }
}
