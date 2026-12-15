//! One local folder per dialog. Only the worker decides who owns an export.
mod access;
mod actions;
mod extras;
mod input;
mod layout;
mod paint;
mod password;
mod requests;
#[cfg(test)]
mod tests;

use files_ops::devices::sharing::{
    Access, Action, AdminError, Error, Export, Share, Status, address, valid_admin_name, valid_name,
};
use std::path::PathBuf;
use stilra_app::ui::{
    TextEdit,
    interact::{FocusRing, PointerFeedback},
    widgets::ScrollWindow,
};
use stilra_sys::time::monotonic_ns;

use super::{App, Network};
use crate::app::menu::PopupMenu;
use layout::Layout;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Name,
    Address,
    Password,
    Add,
    Account,
    Read,
    Write,
    Person,
    Enable,
    Remove,
    Extra,
    Secondary,
    Primary,
}
use Control::*;
const CONTROLS: [Control; 13] = [
    Name, Address, Password, Add, Account, Read, Write, Person, Enable, Remove, Extra, Secondary,
    Primary,
];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Checking,
    Failure,
    Managed,
    Legacy,
    Restricted,
    AddPerson,
    Stop,
    Revoke,
    Transfer,
    Setup,
    Conflict,
    NameConflict,
    Ready,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Button(Control),
    Person(usize),
    Option(usize),
    Outside,
}

const ENABLE: &str = "programs.stilra.sambaAdmin.enable = true;";

pub(super) struct Sharing {
    path: PathBuf,
    name: TextEdit,
    status: Option<Status>,
    failure: Option<Error>,
    conflict: Option<String>,
    pending: Option<Action>,
    page: Page,
    transfer: Option<String>,
    people: Vec<(String, Access)>,
    accounts: Vec<String>,
    account: usize,
    access: Access,
    person: usize,
    scroll: ScrollWindow,
    feed: stilra_app::ScrollFeed,
    dropdown: stilra_app::ui::widgets::DropdownSearch,
    choice: Option<usize>,
    focus: FocusRing<{ CONTROLS.len() }>,
    pointer: PointerFeedback<Target>,
    sample: u64,
    copied: stilra_app::text_field::CopyStatus<Control>,
    password: Option<Box<password::Password>>,
    password_notice_until: Option<u64>,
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
            page: Page::Checking,
            transfer: None,
            people: vec![],
            accounts: vec![],
            account: 0,
            access: Access::ReadOnly,
            person: 0,
            scroll: ScrollWindow::new(44, 2, 0),
            feed: Default::default(),
            dropdown: stilra_app::ui::widgets::Dropdown::scrolling(false),
            choice: None,
            focus: FocusRing::new(Secondary as usize),
            pointer: PointerFeedback::default(),
            sample: u64::MAX,
            copied: Default::default(),
            password: None,
            password_notice_until: None,
        }
    }

    fn share(&self) -> Option<&Share> {
        self.status.as_ref()?.current.as_ref()
    }
    fn creating(&self) -> bool {
        self.status.is_some() && self.share().is_none()
    }
    fn address(&self) -> Option<String> {
        let name = self.share().map_or_else(|| self.name.value(), Share::name);
        address(&self.status.as_ref()?.host, name)
    }
    fn invalid(&self) -> Option<&'static str> {
        let name = self.name.value();
        if self.conflict.as_deref() == Some(name) {
            return Some("That name is already in use. Choose another.");
        }
        let valid = if self.page == Page::Legacy {
            valid_name(name)
        } else {
            valid_admin_name(name)
        };
        (!valid).then_some("Choose a valid share name.")
    }
    fn reset_focus(&mut self, control: Control) {
        self.focus = FocusRing::new(control as usize);
        self.reset_pointer();
        self.name.stop_caret();
        self.copied = Default::default();
        self.password_notice_until = None;
    }
    fn show(&mut self, page: Page, control: Control) {
        self.page = page;
        self.reset_focus(control);
    }
    fn inspected(&mut self, status: Status) {
        self.conflict = None;
        self.person = 0;
        self.people.clear();
        let mut page = match &status.current {
            Some(Share::Configured(name)) => {
                let retry = self.transfer.as_ref() == Some(name);
                if !retry {
                    self.access = Access::ReadOnly;
                }
                self.transfer = Some(name.clone());
                if !status.eligible || !valid_admin_name(name) {
                    Page::Restricted
                } else if retry {
                    Page::Conflict
                } else {
                    Page::Transfer
                }
            }
            Some(Share::Usershare(s)) => {
                self.access = s.access.unwrap_or(Access::ReadOnly);
                if s.can_edit() {
                    Page::Legacy
                } else {
                    Page::Restricted
                }
            }
            Some(Share::Managed(export)) => {
                self.people.extend(
                    export
                        .readers
                        .iter()
                        .cloned()
                        .map(|name| (name, Access::ReadOnly)),
                );
                self.people.extend(
                    export
                        .writers
                        .iter()
                        .cloned()
                        .map(|name| (name, Access::ReadWrite)),
                );
                self.people.sort_by_key(|(name, _)| name != &status.owner);
                Page::Managed
            }
            None if status.managed => {
                self.people.push((status.owner.clone(), Access::ReadOnly));
                if self.transfer.is_some() {
                    Page::Ready
                } else {
                    Page::Managed
                }
            }
            None if self.transfer.is_some() => Page::Setup,
            None => {
                self.access = Access::ReadOnly;
                Page::Legacy
            }
        };
        if let Some(name) = status
            .current
            .as_ref()
            .map(Share::name)
            .or(self.transfer.as_deref())
        {
            self.name = TextEdit::new(name.to_owned(), name.len());
            self.name.end();
        }
        if matches!(page, Page::Managed | Page::Legacy | Page::Restricted) {
            self.transfer = None;
        }
        if matches!(page, Page::Transfer | Page::Ready) && !valid_admin_name(self.name.value()) {
            page = Page::Restricted;
        }
        self.status = Some(status);
        self.sync_people();
        let focus = match page {
            Page::Managed | Page::Legacy => Name,
            Page::Ready => Secondary,
            _ => Primary,
        };
        self.show(page, focus);
    }
    pub(super) fn password_caret(
        &mut self,
        now: u64,
    ) -> Option<(Option<u64>, Option<stilra_app::ui::Rect>)> {
        self.password.as_mut().map(|p| p.caret_deadline(now))
    }
    pub(super) fn edit(&mut self) -> Option<&mut TextEdit> {
        (self.password.is_none() && self.enabled(Name) && self.focus.stop() == Name as usize)
            .then_some(&mut self.name)
    }
    pub(super) fn reset_pointer(&mut self) {
        self.pointer = PointerFeedback::default();
        self.choice = None;
        if let Some(prompt) = &mut self.password {
            prompt.reset_pointer();
        }
    }
    pub(super) fn blur(&mut self) {
        self.name.stop_caret();
        self.reset_pointer();
        self.focus.pointer(None, monotonic_ns());
        if let Some(prompt) = &mut self.password {
            prompt.blur();
        }
    }
    pub(super) fn advance(&mut self, now: u64, animate: bool) -> bool {
        if let Some(prompt) = &mut self.password {
            return prompt.advance(now, animate);
        }
        self.sample = if animate { now } else { u64::MAX };
        self.scroll.set_animate(animate);
        let (changed, moving) = if self.page == Page::AddPerson {
            let window = self.dropdown.window_mut();
            window.set_animate(animate);
            window.tick(now)
        } else {
            self.scroll.tick(now)
        };
        changed
            || moving
            || animate && (self.focus.moving(now) || self.pointer.moving(now, |_| true))
    }
}
