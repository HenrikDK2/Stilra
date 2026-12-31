//! Network browser dialog, SMB/GVfs mount service, authentication, discovery, and layout.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

pub mod active;
pub mod auth;
pub mod discovery;
pub mod fields;
mod interact;
pub mod layout;
pub mod mount;
mod paint;
pub mod status;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_ops::network::{Entry, Location};
use files_sidebar::Sidebar;
use stilra_app::{
    ScrollFeed,
    ui::{
        TextEdit,
        interact::{FocusRing, PointerFeedback},
        widgets::ScrollWindow,
    },
};

pub use active::Active;
pub use discovery::Discovery;
pub use fields::Authentication;

#[derive(Default)]
pub struct Network {
    pub active: Active,
    pub token: u64,
    pub stop: Option<Arc<AtomicBool>>,
}

impl Drop for Network {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

pub struct Dialog {
    pub location: Location,
    pub listing: Location,
    pub address: TextEdit,
    pub rejected_credentials: bool,
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
    pub scroll: ScrollWindow,
    pub scroll_feed: ScrollFeed,
    pub scrollbar_drag: Option<stilra_app::ui::scroll::thumb::Drag>,
    pub phase: Phase,
    pub discovery: Option<Discovery>,
    pub error: Option<String>,
    pub authentication: Option<Authentication>,
    pub focus: FocusRing<10>,
    pub pointer: PointerFeedback<Target>,
    pub sample: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    Listing,
    Discovering,
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Location,
    Address,
    Refresh,
    Entries,
    Username,
    Domain,
    Password,
    Guest,
    Cancel,
    Open,
}

impl Focus {
    pub const ALL: [Self; 10] = [
        Self::Location,
        Self::Address,
        Self::Refresh,
        Self::Entries,
        Self::Username,
        Self::Domain,
        Self::Password,
        Self::Guest,
        Self::Cancel,
        Self::Open,
    ];
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Parent,
    Refresh,
    Entry(usize),
    Guest,
    Cancel,
    Open,
}

impl Network {
    pub fn open(&self) -> bool {
        !matches!(self.active, Active::Closed)
    }

    pub fn active_action(&self) -> bool {
        self.active.browse().is_some()
    }

    pub fn accepts(&self, token: u64) -> bool {
        self.active.browse().is_some() && self.token == token
    }

    // Listing reuses a mount's token, but cannot accept another mount reply.
    pub fn accepts_mount(&self, token: u64) -> bool {
        self.token == token
            && self.active.browse().is_some_and(|dialog| {
                let challenge = dialog
                    .authentication
                    .as_ref()
                    .is_some_and(|auth| auth.request == Some(token) && auth.challenge.is_some());
                dialog.phase == Phase::Connecting || challenge
            })
    }

    pub fn listed(
        &mut self,
        token: u64,
        location: &Location,
        entries: Vec<Entry>,
        now: u64,
    ) -> bool {
        if !self.accepts(token) {
            return false;
        }

        let Some(dialog) = self.active.browse_mut() else {
            return false;
        };

        if !matches!(dialog.phase, Phase::Listing | Phase::Discovering)
            || dialog.location != *location
        {
            return false;
        }

        let refreshing = dialog.phase == Phase::Discovering;
        let previous = dialog.selected;
        let visible = dialog.scrollbar_drag.is_none()
            && dialog.focus() == Focus::Entries
            && dialog
                .selected
                .is_some_and(|index| dialog.scroll.visible().contains(&index));
        dialog.update_selection(&entries);
        if dialog.entries != entries {
            if matches!(
                dialog.pointer.hovered().or(dialog.pointer.pressed()),
                Some(Target::Entry(_))
            ) {
                dialog.pointer = Default::default();
            }
            dialog.scrollbar_drag = None;
        }
        dialog.listing = location.clone();
        dialog.entries = entries;
        dialog.scroll.set_count(dialog.entries.len());

        if !refreshing {
            dialog.scroll.jump_to_row(0);
        } else if visible
            && previous != dialog.selected
            && let Some(index) = dialog.selected
        {
            dialog.scroll.reveal(index, now);
        }

        dialog.phase = Phase::Ready;
        if dialog
            .discovery
            .as_mut()
            .is_some_and(|discovery| !discovery.complete(now))
        {
            dialog.discovery = None;
        }

        if !dialog.enabled(dialog.focus()) {
            dialog.focus.goto(Focus::Address as usize, now);
        }
        self.stop = None;
        true
    }

    pub fn advance(&mut self, now: u64, animate: bool) -> bool {
        if let Some(sharing) = self.active.sharing_mut() {
            return sharing.advance(now, animate);
        }

        let Some(dialog) = self.active.browse_mut() else {
            return false;
        };

        dialog.sample = if animate { now } else { u64::MAX };
        dialog.scroll.set_animate(animate);
        let (moved, scrolling) = dialog.scroll.tick(now);

        moved
            || scrolling
            || animate && (dialog.focus.moving(now) || dialog.pointer.moving(now, |_| true))
    }
}

impl Dialog {
    pub fn new() -> Self {
        Self {
            location: Location::root(),
            listing: Location::root(),
            address: TextEdit::default(),
            rejected_credentials: false,
            entries: Vec::new(),
            selected: None,
            scroll: ScrollWindow::new(layout::PITCH, layout::ROWS, 0),
            scroll_feed: ScrollFeed::default(),
            scrollbar_drag: None,
            phase: Phase::Ready,
            discovery: None,
            error: None,
            authentication: None,
            focus: FocusRing::new(Focus::Address as usize),
            pointer: PointerFeedback::default(),
            sample: u64::MAX,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Connecting | Phase::Listing)
    }

    pub fn focus(&self) -> Focus {
        Focus::ALL[self.focus.stop()]
    }

    pub fn set_address(&mut self, value: &str) {
        self.rejected_credentials = false;
        self.address = TextEdit::new(value.to_owned(), 0);
        self.address.end();
    }

    pub fn enabled(&self, focus: Focus) -> bool {
        if focus == Focus::Cancel {
            return true;
        }

        if let Some(auth) = &self.authentication {
            // Retry requests a new challenge. No field edits can be sent before it arrives.
            return !self.busy()
                && (focus == Focus::Open || auth.challenge.is_some())
                && match focus {
                    Focus::Username => auth.prompt.username() && !auth.guest,
                    Focus::Domain => auth.prompt.domain() && !auth.guest,
                    Focus::Password => auth.prompt.password() && !auth.guest,
                    Focus::Guest => auth.prompt.anonymous(),
                    Focus::Open => true,
                    _ => false,
                };
        }

        match focus {
            Focus::Address => !self.connecting(),
            Focus::Location => self.listing.parent().is_some(),
            Focus::Refresh => self.phase == Phase::Ready,
            Focus::Entries => !self.busy() && !self.entries.is_empty(),
            Focus::Open => !self.connecting() && self.primary_destination().is_some(),
            _ => false,
        }
    }

    pub fn connecting(&self) -> bool {
        self.phase == Phase::Connecting && !self.location.lists_servers()
    }
}

impl Default for Dialog {
    fn default() -> Self {
        Self::new()
    }
}

pub fn is_address(value: &str) -> bool {
    value
        .trim()
        .get(..4)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("smb:"))
}

pub fn omit_known_servers(location: &Location, entries: &mut Vec<Entry>, sidebar: &Sidebar) {
    if !location.lists_servers() {
        return;
    }
    let mounted = sidebar.mounted_shares();
    entries.retain(|entry| {
        !mounted
            .iter()
            .chain(sidebar.saved_shares.iter().map(|saved| &saved.location))
            .any(|known| known.same_server(&entry.location))
    });
}
