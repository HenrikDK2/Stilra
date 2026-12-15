mod auth;
mod browse;
mod discovery;
mod fields;
mod input;
mod lan;
mod layout;
mod mount;
mod notification;
mod paint;
mod pointer;
mod refresh;
mod scroll;
mod service;
mod sharing;
mod status;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_tests;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use files_ops::network::{Entry, Location};
use stilra_app::{
    ScrollFeed,
    system_bus::SystemHandle,
    ui::{
        TextEdit,
        interact::{FocusRing, PointerFeedback},
        widgets::ScrollWindow,
    },
};

use super::App;
use discovery::Discovery;
use fields::Authentication;

#[derive(Default)]
pub(super) struct Network {
    active: Active,
    service: Option<SystemHandle<'static, App, mount::MountService>>,
    lan: Option<SystemHandle<'static, App, stilra_network::Network>>,
    token: u64,
    stop: Option<Arc<AtomicBool>>,
}

// Both dialogs contain substantial editable state. Allocate only the active one.
#[derive(Default)]
enum Active {
    #[default]
    Closed,
    Browse(Box<Dialog>),
    Sharing(Box<sharing::Sharing>),
}

impl Active {
    fn browse(&self) -> Option<&Dialog> {
        match self {
            Self::Browse(dialog) => Some(dialog),
            _ => None,
        }
    }

    fn browse_mut(&mut self) -> Option<&mut Dialog> {
        match self {
            Self::Browse(dialog) => Some(dialog),
            _ => None,
        }
    }

    fn sharing(&self) -> Option<&sharing::Sharing> {
        match self {
            Self::Sharing(dialog) => Some(dialog),
            _ => None,
        }
    }

    fn sharing_mut(&mut self) -> Option<&mut sharing::Sharing> {
        match self {
            Self::Sharing(dialog) => Some(dialog),
            _ => None,
        }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Relaxed);
        }

        if let Some(service) = &self.service {
            let _ = service.command(|mount, bus| mount.cancel(bus, self.token));
        }
    }
}

struct Dialog {
    location: Location,
    listing: Location,
    address: TextEdit,
    rejected_credentials: bool,
    entries: Vec<Entry>,
    selected: Option<usize>,
    scroll: ScrollWindow,
    scroll_feed: ScrollFeed,
    scrollbar_drag: Option<stilra_app::ui::scroll::thumb::Drag>,
    phase: Phase,
    discovery: Option<Discovery>,
    error: Option<String>,
    authentication: Option<Authentication>,
    focus: FocusRing<10>,
    pointer: PointerFeedback<Target>,
    sample: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Connecting,
    Listing,
    Discovering,
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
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
    const ALL: [Self; 10] = [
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
enum Target {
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

    fn accepts(&self, token: u64) -> bool {
        self.active.browse().is_some() && self.token == token
    }

    // Listing reuses a mount's token, but cannot accept another mount reply.
    fn accepts_mount(&self, token: u64) -> bool {
        self.token == token
            && self.active.browse().is_some_and(|dialog| {
                let challenge = dialog
                    .authentication
                    .as_ref()
                    .is_some_and(|auth| auth.request == Some(token) && auth.challenge.is_some());
                dialog.phase == Phase::Connecting || challenge
            })
    }

    fn listed(&mut self, token: u64, location: &Location, entries: Vec<Entry>, now: u64) -> bool {
        if !self.accepts(token) {
            return false;
        }

        let dialog = self.active.browse_mut().expect("network dialog");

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

    pub(super) fn advance(&mut self, now: u64, animate: bool) -> bool {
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
    fn new() -> Self {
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

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Connecting | Phase::Listing)
    }

    fn focus(&self) -> Focus {
        Focus::ALL[self.focus.stop()]
    }

    fn set_address(&mut self, value: &str) {
        self.rejected_credentials = false;
        self.address = TextEdit::new(value.to_owned(), 0);
        self.address.end();
    }

    fn enabled(&self, focus: Focus) -> bool {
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

    fn connecting(&self) -> bool {
        self.phase == Phase::Connecting && !self.location.lists_servers()
    }
}

pub(super) fn is_address(value: &str) -> bool {
    value
        .trim()
        .get(..4)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("smb:"))
}
