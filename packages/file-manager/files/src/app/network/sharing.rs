//! Publish a local folder through Samba. Keep the requested folder and worker
//! generation together so a late reply cannot act on a different selection.
mod input;
mod paint;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use files_ops::{
    devices::sharing::{Action, Error, Share, Status, address, valid_name},
    lanes::Priority,
    loader::Task,
};
use stilra_app::ui::{
    TextEdit,
    interact::{FocusRing, PointerFeedback},
    widgets::CopyFeedback,
};
use stilra_sys::time::monotonic_ns;

use super::{App, Network};
use crate::app::menu::PopupMenu;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Content,
    Secondary,
    Primary,
}

use Control::{Content, Primary, Secondary};

const CONTROLS: [Control; 3] = [Content, Secondary, Primary];
const ACCESS: &str =
    "Read-only for signed-in Samba users who can access this folder. Guests can’t connect.";

pub(super) struct Sharing {
    path: PathBuf,
    name: TextEdit,
    status: Option<Status>,
    failure: Option<Error>,
    conflict: Option<String>,
    pending: Option<Action>,
    confirming: bool,
    focus: FocusRing<3>,
    pointer: PointerFeedback<Control>,
    sample: u64,
    copied: CopyFeedback,
    copied_until: Option<u64>,
}

impl Sharing {
    fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let mut name = TextEdit::new(name.to_owned(), name.len());
        name.end();
        Self {
            path,
            name,
            status: None,
            failure: None,
            conflict: None,
            pending: None,
            confirming: false,
            focus: FocusRing::new(Secondary as usize),
            pointer: PointerFeedback::default(),
            sample: u64::MAX,
            copied: CopyFeedback::Idle,
            copied_until: None,
        }
    }

    fn share(&self) -> Option<&Share> {
        self.status.as_ref()?.current.as_ref()
    }

    fn creating(&self) -> bool {
        self.status.is_some() && self.share().is_none()
    }

    fn invalid(&self) -> Option<&'static str> {
        let name = self.name.value();
        if !valid_name(name) {
            Some(Error::InvalidName.message())
        } else if self.conflict.as_deref() == Some(name) {
            Some("This name is already in use. Choose another.")
        } else {
            None
        }
    }

    fn address(&self) -> Option<String> {
        let name = self
            .share()
            .map_or_else(|| self.name.value(), |s| s.name.as_str());
        address(&self.status.as_ref()?.host, name)
    }

    fn enabled(&self, control: Control) -> bool {
        if let Some(action) = &self.pending {
            return matches!(action, Action::Inspect) && control == Secondary;
        }
        match control {
            Content => !self.confirming && (self.creating() || self.address().is_some()),
            Secondary => self.share().is_none_or(|s| s.owned),
            Primary => !self.creating() || self.invalid().is_none(),
        }
    }

    fn reset_focus(&mut self, control: Control) {
        self.focus = FocusRing::new(control as usize);
        self.reset_pointer();
        self.name.stop_caret();
        self.copied = CopyFeedback::Idle;
        self.copied_until = None;
    }

    fn submitted(&mut self, action: Action, accepted: bool) {
        if accepted {
            self.pending = Some(action);
            self.reset_focus(Secondary);
        } else {
            self.receive(Err(Error::Failed));
        }
    }

    fn receive(&mut self, result: Result<Status, Error>) {
        self.pending = None;
        self.confirming = false;
        self.failure = None;
        match result {
            Ok(status) => {
                self.status = Some(status);
                self.conflict = None;
            }
            Err(Error::Conflict | Error::InvalidName) if self.creating() => {
                self.conflict = Some(self.name.value().to_owned());
                self.name.end();
            }
            Err(error) => {
                self.status = None;
                self.failure = Some(error);
            }
        }
        self.reset_focus(if self.creating() { Content } else { Primary });
    }

    pub(super) fn edit(&mut self) -> Option<&mut TextEdit> {
        (self.creating() && self.pending.is_none() && self.focus.stop() == Content as usize)
            .then_some(&mut self.name)
    }

    pub(super) fn reset_pointer(&mut self) {
        self.pointer = PointerFeedback::default();
    }

    pub(super) fn blur(&mut self) {
        self.name.stop_caret();
        self.reset_pointer();
        self.focus.pointer(None, monotonic_ns());
    }

    pub(super) fn advance(&mut self, now: u64, animate: bool) -> bool {
        self.sample = if animate { now } else { u64::MAX };
        animate && (self.focus.moving(now) || self.pointer.moving(now, |_| true))
    }
}

enum DialogUpdate {
    Ignore,
    Close,
    Redraw,
}

struct ShareReply {
    refresh_mounts: bool,
    dialog: DialogUpdate,
}

impl Network {
    fn pending_share(
        &mut self,
        token: u64,
        path: &std::path::Path,
        action: &Action,
    ) -> Option<&mut Sharing> {
        if self.token != token {
            return None;
        }
        self.sharing
            .as_mut()
            .filter(|dialog| dialog.path == path && dialog.pending.as_ref() == Some(action))
    }

    fn finish_share(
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
                if matches!(action, Action::Stop(_))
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
        self.network.sharing = Some(Sharing::new(path));
        self.drop_layout_changed();
        self.request_sharing(Action::Inspect);
    }

    fn request_sharing(&mut self, action: Action) {
        let Some(dialog) = &mut self.network.sharing else {
            return;
        };
        if dialog.pending.is_some() {
            return;
        }
        self.network.token = PopupMenu::next_token();
        let task = Task::Sharing(
            dialog.path.clone(),
            action.clone(),
            self.settings.hidden_mounts.clone(),
        );
        let accepted = self
            .lanes
            .load(self.network.token, None, Priority::Visible, task);
        dialog.submitted(action, accepted);
        self.invalidate();
        self.refresh_main_feedback();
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
                self.refresh_main_feedback();
            }
        }
    }

    pub(super) fn sharing_deadline(&mut self, now: u64) -> Option<u64> {
        let dialog = self.network.sharing.as_mut()?;
        let due = dialog.copied_until?;
        if now < due {
            return Some(due);
        }
        dialog.copied_until = None;
        dialog.copied = CopyFeedback::Idle;
        self.invalidate();
        None
    }
}
