//! The share popover for one local folder, anchored to it. Only the worker
//! decides who owns an export; the helper checks every change again.
mod choices;
mod events;
mod fit;
mod input;
mod labels;
mod lines;
mod menus;
mod paint;
mod place;
mod popup;
mod reach;
mod requests;
mod rows;
#[cfg(test)]
mod tests;
mod watch;

use files_ops::devices::sharing::{
    Access, Action, Availability, Change, Error, Export, Issued, Network as Lan, Permission,
    Person, Share, Status, valid_admin_name,
};
use std::path::PathBuf;
use stilra_app::ui::{
    Rect, TextEdit,
    interact::PointerFeedback,
    widgets::{CopyFeedback, Menu},
};

use super::{App, Network};
use lines::Line;
pub(super) use place::Here;
pub(super) use watch::Owners;

fn access(permission: Permission) -> Access {
    match permission {
        Permission::View => Access::ReadOnly,
        Permission::Edit => Access::ReadWrite,
    }
}

fn permission(access: Access) -> Permission {
    match access {
        Access::ReadOnly => Permission::View,
        Access::ReadWrite => Permission::Edit,
    }
}

/// A question answered from the footer: Cancel (0) or the action (1).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Question {
    Stop,
    /// First share while on a local network that isn't marked private.
    Ask,
    /// A choice that opens the share to a network that isn't private.
    Risk(Availability),
    /// Mark the current local network private.
    Trust,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Opened {
    Available,
    Person(String),
    Device(String, files_ops::devices::sharing::Device, bool),
    Banned(files_ops::devices::sharing::Device),
    Here,
}

struct Popup {
    kind: Opened,
    line: usize,
    menu: Menu,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Switch,
    Line(usize),
    Button(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Switch,
    Line(usize),
    Button(usize),
    Item(usize),
    Outside,
}

pub(super) struct Sharing {
    path: PathBuf,
    anchor: Rect,
    status: Option<Status>,
    failure: Option<Error>,
    /// The last change that failed, shown under the rows.
    error: Option<Error>,
    pending: Option<Action>,
    /// Sent once the pending action succeeds.
    then: Option<Action>,
    /// People chosen before the folder is shared.
    draft: Vec<(String, Access)>,
    /// Where it will be available once shared.
    available: Availability,
    question: Option<Question>,
    details: bool,
    /// The person whose devices are shown.
    page: Option<String>,
    popup: Option<Popup>,
    name: Option<TextEdit>,
    issued: Option<Issued>,
    declined: bool,
    /// The owner's view changed while a request was out.
    reread: bool,
    here: Option<Here>,
    focus: Focus,
    pointer: PointerFeedback<Hit>,
    sample: u64,
    copied: Option<(usize, CopyFeedback, u64)>,
    zone: stilra_time::TimeZone,
    /// How far the addresses have grown in once shared: 0 hidden, 1 shown.
    reveal: f32,
    /// The risky choice the owner accepted for the first share.
    confirmed: Option<Availability>,
    /// The risk question came from turning sharing on.
    applying: bool,
    reveal_from_ns: Option<u64>,
}

impl Sharing {
    fn new(path: PathBuf, anchor: Rect) -> Self {
        Self {
            path,
            anchor,
            status: None,
            failure: None,
            error: None,
            pending: None,
            then: None,
            draft: Vec::new(),
            available: Availability::Private,
            question: None,
            details: false,
            page: None,
            popup: None,
            name: None,
            issued: None,
            declined: false,
            reread: false,
            here: None,
            focus: Focus::Switch,
            pointer: PointerFeedback::default(),
            sample: u64::MAX,
            copied: None,
            zone: stilra_time::TimeZone::load().unwrap_or_else(|_| stilra_time::TimeZone::utc()),
            reveal: 0.,
            confirmed: None,
            applying: false,
            reveal_from_ns: None,
        }
    }

    fn export(&self) -> Option<&Export> {
        match self.status.as_ref()?.current.as_ref()? {
            Share::Managed(export) => Some(export),
            _ => None,
        }
    }

    fn shared(&self) -> bool {
        self.export().is_some()
    }

    /// Sharing turned on and waiting for the administrator.
    fn starting(&self) -> bool {
        matches!(
            &self.pending,
            Some(Action::Apply {
                before: None,
                after: Some(_)
            })
        ) || matches!(&self.then, Some(Action::Apply { before: None, .. }))
    }

    fn share_name(&self) -> Option<&str> {
        let name = self.path.file_name()?.to_str()?;
        valid_admin_name(name).then_some(name)
    }

    /// One line why this folder can't be shared here, if it can't.
    fn refusal(&self) -> Option<String> {
        if let Some(error) = self.failure {
            return Some(error.message().into());
        }
        let status = self.status.as_ref()?;
        if let Some(reason) = status.refusal {
            return Some(lines::refusal(reason));
        }
        let text = match &status.current {
            Some(Share::Configured(_)) => "The system configuration shares this folder.",
            Some(Share::Usershare(_)) => "Another sharing tool shares this folder.",
            _ if !status.managed => "Enable Samba management in the system configuration.",
            _ if self.share_name().is_none() => "Rename this folder to share it.",
            _ => return None,
        };
        Some(text.into())
    }

    /// Everyone with access, by account, in the order they were added.
    fn members(&self) -> Vec<(String, Access)> {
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

    fn people(&self) -> &[Person] {
        self.status.as_ref().map_or(&[], |s| &s.people.people)
    }

    fn person(&self, account: &str) -> Option<&Person> {
        self.people().iter().find(|p| p.account == account)
    }

    fn display<'a>(&'a self, account: &'a str) -> &'a str {
        self.person(account).map_or(account, |p| p.name.as_str())
    }

    fn availability(&self) -> Availability {
        self.export()
            .map_or_else(|| self.available.clone(), |e| e.available.clone())
    }

    /// This folder's export with `members` and `available`.
    fn draft_export(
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

    fn update(&self, after: Option<Export>) -> Action {
        Action::Apply {
            before: self.export().cloned().map(Box::new),
            after: after.map(Box::new),
        }
    }

    /// Replace the members of a shared folder, or the draft before sharing.
    fn set_members(&mut self, members: Vec<(String, Access)>) -> Option<Action> {
        if !self.shared() {
            self.draft = members;
            return None;
        }
        let after = self.draft_export(&members, self.availability())?;
        Some(self.update(Some(after)))
    }

    fn lines(&self) -> Vec<Line> {
        lines::build(self)
    }

    /// Where keyboard focus lands for the current content.
    fn settle_focus(&mut self) {
        self.focus = if self.question.is_some() {
            Focus::Button(0)
        } else if self.page.is_some() || self.shared() && self.name.is_none() {
            Focus::Line(0)
        } else {
            Focus::Switch
        };
        if let Some(index) = self.name.as_ref().and_then(|_| {
            self.lines()
                .iter()
                .position(|line| matches!(line, Line::Field))
        }) {
            self.focus = Focus::Line(index);
        }
    }

    pub(super) fn edit(&mut self) -> Option<&mut TextEdit> {
        let field = matches!(self.focus, Focus::Line(i) if matches!(self.lines().get(i), Some(Line::Field)));
        if field && self.pending.is_none() {
            self.name.as_mut()
        } else {
            None
        }
    }

    pub(super) fn reset_pointer(&mut self) {
        self.pointer = PointerFeedback::default();
    }

    pub(super) fn blur(&mut self) {
        if let Some(name) = &mut self.name {
            name.stop_caret();
        }
        self.reset_pointer();
    }

    pub(super) fn advance(&mut self, now: u64, animate: bool) -> bool {
        self.sample = if animate { now } else { u64::MAX };
        let menu = self.popup.as_mut().is_some_and(|popup| {
            popup.menu.set_frame(now, animate);
            popup.menu.scroll_tick().1
        });
        let revealing = self.advance_reveal(now, animate);
        menu || revealing || animate && self.pointer.moving(now, |_| true)
    }

    /// Fade and grow the addresses in after sharing turns on; true while moving.
    fn advance_reveal(&mut self, now: u64, animate: bool) -> bool {
        if !self.shared() {
            self.reveal = 0.;
            self.reveal_from_ns = None;
            return false;
        }
        if self.reveal >= 1. {
            return false;
        }
        if !animate {
            self.reveal = 1.;
            return false;
        }
        let from = *self.reveal_from_ns.get_or_insert(now);
        let linear = (now.saturating_sub(from) as f32 / fit::REVEAL_NS as f32).min(1.);
        self.reveal = stilra_app::ui::interact::Ease::smoothstep(linear);
        self.reveal < 1.
    }
}
