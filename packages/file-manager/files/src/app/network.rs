mod auth;
mod browse;
mod discovery;
mod fields;
mod input;
mod layout;
mod manual;
mod mount;
mod navigation;
mod notification;
mod paint;
mod pointer;
mod refresh;
mod scroll;
mod service;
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
use navigation::Navigation;

#[derive(Default)]
pub(super) struct Network {
    dialog: Option<Dialog>,
    service: Option<SystemHandle<'static, App, mount::MountService>>,
    token: u64,
    stop: Option<Arc<AtomicBool>>,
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
    navigation: Navigation,
    address: TextEdit,
    manual: bool,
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
    focus: FocusRing<11>,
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
    Manual,
    Username,
    Domain,
    Password,
    Guest,
    Cancel,
    Open,
}

impl Focus {
    const ALL: [Self; 11] = [
        Self::Location,
        Self::Address,
        Self::Refresh,
        Self::Entries,
        Self::Manual,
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
    Manual,
    Parent,
    Location(usize),
    Refresh,
    Entry(usize),
    Guest,
    Cancel,
    Open,
}

impl Network {
    pub fn open(&self) -> bool {
        self.dialog.is_some()
    }

    fn accepts(&self, token: u64) -> bool {
        self.dialog.is_some() && self.token == token
    }

    // Listing reuses a mount's token, but cannot accept another mount reply.
    fn accepts_mount(&self, token: u64) -> bool {
        self.token == token
            && self.dialog.as_ref().is_some_and(|dialog| {
                let challenge = dialog
                    .authentication
                    .as_ref()
                    .is_some_and(|auth| auth.request == Some(token) && auth.challenge.is_some());
                !dialog.manual && (dialog.phase == Phase::Connecting || challenge)
            })
    }

    fn listed(&mut self, token: u64, location: &Location, entries: Vec<Entry>, now: u64) -> bool {
        if !self.accepts(token) {
            return false;
        }

        let dialog = self.dialog.as_mut().expect("network dialog");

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
        let selected = dialog
            .selected
            .and_then(|index| dialog.entries.get(index))
            .map(|entry| &entry.location);
        let next = selected
            .and_then(|selected| entries.iter().position(|entry| entry.location == *selected));
        if !dialog.manual && dialog.entries != entries {
            dialog.pointer = Default::default();
            dialog.scrollbar_drag = None;
        }
        dialog.entries = entries;
        dialog.selected = next.or_else(|| (!dialog.entries.is_empty()).then_some(0));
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

        if !dialog.manual
            && ((!refreshing && dialog.focus() == Focus::Open) || !dialog.enabled(dialog.focus()))
        {
            dialog.focus_browser(now);
        }
        self.stop = None;
        true
    }

    pub(super) fn advance(&mut self, now: u64, animate: bool) -> bool {
        let Some(dialog) = &mut self.dialog else {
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
            navigation: Navigation::default(),
            address: TextEdit::default(),
            manual: false,
            rejected_credentials: false,
            entries: Vec::new(),
            selected: None,
            scroll: ScrollWindow::new(layout::PITCH, 1, 0),
            scroll_feed: ScrollFeed::default(),
            scrollbar_drag: None,
            phase: Phase::Ready,
            discovery: None,
            error: None,
            authentication: None,
            focus: FocusRing::new(Focus::Open as usize),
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

        if self.manual {
            return match focus {
                Focus::Location | Focus::Address => true,
                Focus::Open => self.chosen().is_some(),
                _ => false,
            };
        }

        match focus {
            Focus::Location => {
                !self.lists_servers() && self.navigation.selected(&self.location).is_some()
            }
            Focus::Refresh => self.error.is_none() && !self.busy(),
            Focus::Manual => true,
            Focus::Entries => !self.busy() && self.error.is_none() && !self.entries.is_empty(),
            Focus::Open => !self.busy() && self.primary_destination().is_some(),
            _ => false,
        }
    }

    fn resize(&mut self, area: stilra_app::ui::Rect) {
        let rows = layout::Geometry::for_dialog(area, self).rows.max(1);
        // Preserve the pixel offset and any live wheel gesture when discovery
        // changes the rows without changing the viewport.
        let max = self.entries.len().saturating_sub(rows) as i32 * layout::PITCH;
        if self.scroll.max() == max && self.entries.len() > rows {
            return;
        }
        let first = self.scroll.first();
        let first = self.selected.map_or(first, |index| {
            first.clamp(index.saturating_sub(rows - 1), index)
        });
        self.scroll = ScrollWindow::new(layout::PITCH, rows, self.entries.len());
        self.scroll.jump_to_row(first);
    }
}

fn display_address(location: &Location) -> &str {
    if *location == Location::root() {
        ""
    } else {
        location.uri()
    }
}

pub(super) fn is_address(value: &str) -> bool {
    value
        .trim()
        .get(..4)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("smb:"))
}
