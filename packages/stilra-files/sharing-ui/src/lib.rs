//! The share popover for one local folder, anchored to it. Only the worker
//! decides who owns an export; the helper checks every change again.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

mod choices;
mod draft;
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

pub use choices::Effect;
use lines::Line;
pub use place::Here;
pub use watch::{OwnerWatch, Owners};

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

/// A risk question asked from an Available row, or from turning sharing on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum RiskFrom {
    #[default]
    Row,
    Apply,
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
pub enum Hit {
    Switch,
    Line(usize),
    Button(usize),
    Item(usize),
    Outside,
}

/// What the trace reports about the shared folder.
pub struct TraceCounts {
    pub shared: bool,
    pub people: usize,
    pub refused: bool,
}

pub struct Sharing {
    pub path: PathBuf,
    anchor: Rect,
    pub status: Option<Status>,
    pub failure: Option<Error>,
    /// The last change that failed, shown under the rows.
    error: Option<Error>,
    pub pending: Option<Action>,
    /// Sent once the pending action succeeds.
    pub then: Option<Action>,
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
    pub reread: bool,
    pub here: Option<Here>,
    focus: Focus,
    pub pointer: PointerFeedback<Hit>,
    sample: u64,
    pub copied: Option<(usize, CopyFeedback, u64)>,
    zone: stilra_time::TimeZone,
    /// How far the addresses have grown in once shared: 0 hidden, 1 shown.
    reveal: f32,
    /// The risky choice the owner accepted for the first share.
    confirmed: Option<Availability>,
    /// Where the risk question came from.
    risk_from: RiskFrom,
    reveal_from_ns: Option<u64>,
}

impl Sharing {
    pub fn new(path: PathBuf, anchor: Rect, zone: stilra_time::TimeZone) -> Self {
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
            zone,
            reveal: 0.,
            confirmed: None,
            risk_from: RiskFrom::Row,
            reveal_from_ns: None,
        }
    }

    pub fn trace_counts(&self) -> TraceCounts {
        TraceCounts {
            shared: self.shared(),
            people: self.members().len(),
            refused: self.refusal().is_some(),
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

    pub fn edit(&mut self) -> Option<&mut TextEdit> {
        let field = matches!(self.focus, Focus::Line(i) if matches!(self.lines().get(i), Some(Line::Field)));
        if field && self.pending.is_none() {
            self.name.as_mut()
        } else {
            None
        }
    }

    pub fn reset_pointer(&mut self) {
        self.pointer = PointerFeedback::default();
    }

    pub fn blur(&mut self) {
        if let Some(name) = &mut self.name {
            name.stop_caret();
        }
        self.reset_pointer();
    }
}
