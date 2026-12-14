mod browse;
mod fields;
mod input;
mod layout;
mod mount;
mod paint;
mod pointer;
mod service;

#[cfg(test)]
mod tests;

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
use fields::Authentication;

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
    address: TextEdit,
    entries: Vec<Entry>,
    selected: Option<usize>,
    scroll: ScrollWindow,
    scroll_feed: ScrollFeed,
    phase: Phase,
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
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Address,
    Back,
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
        Self::Address,
        Self::Back,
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
    Back,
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

    fn listed(&mut self, token: u64, location: &Location, entries: Vec<Entry>) -> bool {
        if !self.accepts(token) {
            return false;
        }

        let dialog = self.dialog.as_mut().expect("network dialog");

        if dialog.phase != Phase::Listing || dialog.location != *location {
            return false;
        }

        dialog.entries = entries;
        dialog.selected = (!dialog.entries.is_empty()).then_some(0);
        dialog.scroll.set_count(dialog.entries.len());
        dialog.scroll.jump_to_row(0);
        dialog.phase = Phase::Ready;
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
            || animate
                && (dialog.focus.moving(now) || dialog.pointer.moving(now, |_| true))
    }
}

impl Dialog {
    fn new() -> Self {
        Self {
            location: Location::root(),
            address: TextEdit::default(),
            entries: Vec::new(),
            selected: None,
            scroll: ScrollWindow::new(layout::PITCH, 1, 0),
            scroll_feed: ScrollFeed::default(),
            phase: Phase::Ready,
            error: None,
            authentication: None,
            focus: FocusRing::new(Focus::Address as usize),
            pointer: PointerFeedback::default(),
            sample: u64::MAX,
        }
    }

    fn busy(&self) -> bool {
        self.phase != Phase::Ready
    }

    fn focus(&self) -> Focus {
        Focus::ALL[self.focus.stop()]
    }

    fn set_address(&mut self, value: &str) {
        self.address = TextEdit::new(value.to_owned(), 0);
        self.address.end();
    }

    fn chosen(&self) -> Option<Location> {
        let current = display_address(&self.location);

        if self.address.value() != current {
            Location::parse(self.address.value()).ok()
        } else {
            self.selected
                .and_then(|index| self.entries.get(index))
                .map(|entry| entry.location.clone())
                .or_else(|| Location::parse(self.address.value()).ok())
        }
    }

    fn enabled(&self, focus: Focus) -> bool {
        if focus == Focus::Cancel {
            return true;
        }

        if let Some(auth) = &self.authentication {
            return !self.busy()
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
            Focus::Back => self.location.parent().is_some(),
            Focus::Refresh => true,
            Focus::Address => true,
            Focus::Entries => !self.busy() && !self.entries.is_empty(),
            Focus::Open => {
                self.chosen().is_some()
                    && (!self.busy() || self.address.value() != display_address(&self.location))
            }
            _ => false,
        }
    }

    fn resize(&mut self, area: stilra_app::ui::Rect) {
        let rows = layout::Geometry::new(area).rows;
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
