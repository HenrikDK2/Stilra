use super::*;
use choices::Effect;
use stilra_sys::time::monotonic_ns;

pub(super) struct ShareReply {
    pub(super) refresh_mounts: bool,
    pub(super) redraw: bool,
    pub(super) follow: Option<Action>,
}

impl Network {
    pub(super) fn finish_share(
        &mut self,
        token: u64,
        path: &std::path::Path,
        action: &Action,
        result: Result<Status, Error>,
    ) -> ShareReply {
        // Samba may have changed even if confirmation failed or the popover is gone.
        let refresh_mounts = matches!(action, Action::Apply { .. });
        let dialog = self.active.sharing_mut().filter(|d| {
            self.token == token && d.path == path && d.pending.as_ref() == Some(action)
        });
        let Some(dialog) = dialog else {
            return ShareReply {
                refresh_mounts,
                redraw: false,
                follow: None,
            };
        };
        let follow = dialog.receive(action, result);
        ShareReply {
            refresh_mounts,
            redraw: true,
            follow,
        }
    }
}

impl App {
    /// The folder's tile or row when it is in view, else where the menu opened.
    fn sharing_anchor(&self, path: &std::path::Path) -> Rect {
        let entries = &self.list.entries;
        let index = (path.parent() == Some(self.current()))
            .then(|| {
                let name = path.file_name()?;
                (0..entries.visible().len()).find(|&i| {
                    entries.name(entries.visible()[i]).map(std::ffi::OsStr::new) == Some(name)
                })
            })
            .flatten();
        let view = self.layout.list;
        match index.map(|i| view.cell(i, self.list.scroll)) {
            Some(cell) if cell.intersects(view.area()) => cell,
            _ => {
                let (x, y) = self.seat.position();
                Rect::new(x as i32, y as i32, 0, 0)
            }
        }
    }

    /// Keep the popover beside its folder when the window changes size.
    pub(in crate::app) fn anchor_sharing(&mut self) {
        let Some(path) = self.network.active.sharing().map(|s| s.path.clone()) else {
            return;
        };
        let anchor = self.sharing_anchor(&path);
        if let Some(sharing) = self.network.active.sharing_mut() {
            sharing.set_anchor(anchor);
        }
    }

    pub(in crate::app) fn open_sharing(&mut self, path: PathBuf) {
        if !self.prepare_network() {
            return;
        }
        let anchor = self.sharing_anchor(&path);
        let mut sharing = Sharing::new(path, anchor, self.zone.clone());
        sharing.here = self.network.here();
        self.network.active = crate::app::network::Active::Sharing(Box::new(sharing));
        self.network.watch_here();
        self.follow_owner_view(true);
        self.drop_layout_changed();
        self.request_sharing(Action::Inspect);
    }

    pub(super) fn request_sharing(&mut self, action: Action) {
        let Some(dialog) = self.network.active.sharing_mut() else {
            return;
        };
        // A read waits for the request in flight, even an earlier popover's.
        let read = matches!(action, Action::Inspect);
        if read && (dialog.pending.is_some() || self.lanes.sharing_busy()) {
            dialog.reread = true;
            return;
        }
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
        if accepted {
            dialog.pending = Some(action);
        } else {
            dialog.then = None;
            dialog.failure = Some(Error::Failed);
        }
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
        if let Some(sharing) = self.network.active.sharing() {
            self.trace.emit(format_args!(
                "files-sharing shared={} people={} refused={}",
                sharing.shared(),
                sharing.members().len(),
                sharing.refusal().is_some()
            ));
        }
        // A reply for an earlier popover frees the lane for a waiting read.
        let follow = reply.follow.or_else(|| {
            let sharing = self.network.active.sharing_mut()?;
            let waiting = sharing.pending.is_none() && std::mem::take(&mut sharing.reread);
            waiting.then_some(Action::Inspect)
        });
        if let Some(follow) = follow {
            self.request_sharing(follow);
        }
        if reply.redraw {
            self.invalidate();
            self.refresh_sharing_cursor();
        }
    }

    pub(in crate::app::network) fn sharing_deadline(&mut self, now: u64) -> Option<u64> {
        let dialog = self.network.active.sharing_mut()?;
        let (_, _, until) = dialog.copied?;
        if until <= now {
            dialog.copied = None;
            self.invalidate();
            return None;
        }
        Some(until)
    }

    pub(super) fn sharing_effect(&mut self, effect: Option<Effect>) {
        match effect {
            Some(Effect::Close) => self.close_network(),
            Some(Effect::Submit(action)) => self.request_sharing(*action),
            Some(Effect::Copy(line, value)) => {
                let copied = self.copy_clipboard_text(&value);
                if let Some(dialog) = self.network.active.sharing_mut() {
                    let feedback = if copied {
                        CopyFeedback::Copied
                    } else {
                        CopyFeedback::Failed
                    };
                    dialog.copied = Some((line, feedback, monotonic_ns() + 2_000_000_000));
                }
            }
            None => {}
        }
        self.invalidate();
    }
}

impl Sharing {
    /// Apply a reply; returns the follow-up to send, if any.
    pub(super) fn receive(
        &mut self,
        action: &Action,
        result: Result<Status, Error>,
    ) -> Option<Action> {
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
}

impl Sharing {
    /// People invited for this folder before it is shared stay listed until
    /// it is, even across popovers; forgotten ones leave the draft.
    pub(super) fn adopt_invited(&mut self) {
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
