use std::io::ErrorKind;

use files_ops::network::Location;

use super::{Dialog, Entry, Focus, Phase};

impl Dialog {
    pub(super) fn lists_servers(&self) -> bool {
        self.location.lists_servers()
    }

    fn retrying(&self) -> bool {
        !self.manual && self.error.is_some()
    }

    pub(super) fn primary_destination(&self) -> Option<Location> {
        if self.retrying() {
            Some(self.location.clone())
        } else {
            self.chosen()
        }
    }

    pub(super) fn primary_label(&self) -> &'static str {
        if let Some(auth) = &self.authentication {
            if !self.busy() && auth.challenge.is_none() {
                "Retry"
            } else if auth.guest {
                "Connect"
            } else {
                "Sign in"
            }
        } else if self.retrying() {
            "Retry"
        } else if self.chosen().is_some_and(|location| location.is_share()) {
            "Connect"
        } else {
            "Browse"
        }
    }

    pub(super) fn chosen(&self) -> Option<Location> {
        if self.manual {
            let value = self.address.value();
            Location::from_address(value).ok().or_else(|| {
                // The original browse form also accepts explicit discovery roots.
                if self.phase == super::Phase::Direct {
                    return None;
                }
                Location::parse(value).ok().filter(Location::lists_servers)
            })
        } else {
            self.selected
                .and_then(|index| self.entries.get(index))
                .map(|entry| entry.location.clone())
        }
    }

    // Select the first result only once per listing. A refresh that drops the
    // selected server must never redirect Enter to a different destination.
    pub(super) fn update_selection(&mut self, entries: &[Entry]) {
        if self.phase != Phase::Discovering {
            self.had_results = false;
        }
        self.selected = if self.had_results {
            self.selected
                .and_then(|index| self.entries.get(index))
                .and_then(|old| entries.iter().position(|row| row.location == old.location))
        } else {
            (!entries.is_empty()).then_some(0)
        };
        self.had_results |= !entries.is_empty();
    }

    pub(super) fn focus_browser(&mut self, now: u64) {
        let focus = if self.enabled(Focus::Entries) {
            if self.selected.is_some() {
                self.step(0, now);
            }
            Focus::Entries
        } else if self.error.is_some() {
            Focus::Open
        } else {
            Focus::Manual
        };
        self.focus.goto(focus as usize, now);
    }

    pub(super) fn enter_manual(&mut self, now: u64) {
        self.manual = true;
        self.pointer = Default::default();
        self.scrollbar_drag = None;
        self.focus.goto(Focus::Address as usize, now);
        self.address.select_all();
    }

    pub(super) fn leave_manual(&mut self, now: u64) {
        self.manual = false;
        self.pointer = Default::default();
        self.address.stop_caret();
        if self.address.value().contains('@')
            && Location::from_address(self.address.value()).is_err()
        {
            self.set_address("");
        }
        self.focus_browser(now);
    }

    pub(super) fn server(&self) -> Location {
        std::iter::successors(Some(self.location.clone()), Location::parent)
            .find(|location| !location.is_share())
            .unwrap_or_else(|| self.location.clone())
    }

    pub(super) fn authentication_title(&self) -> String {
        format!("Sign in to {}", self.server().label())
    }
}

pub(super) fn listing_error(kind: ErrorKind) -> &'static str {
    match kind {
        ErrorKind::PermissionDenied => {
            "This server does not allow browsing. Enter the full share address to connect."
        }
        ErrorKind::NotFound => {
            "Network browsing is unavailable. Check that gio and the GVfs SMB backend are installed."
        }
        ErrorKind::TimedOut => "The server didn’t respond. Check your connection.",
        _ => "Could not load network locations. Check your connection, then Retry.",
    }
}
