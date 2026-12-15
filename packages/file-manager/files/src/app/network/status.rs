use std::io::ErrorKind;

use files_ops::network::Location;

use super::{Dialog, Entry, Focus};

impl Dialog {
    pub(super) fn lists_servers(&self) -> bool {
        self.listing.lists_servers()
    }

    pub(super) fn primary_destination(&self) -> Option<Location> {
        self.chosen()
            .filter(|target| target.is_share() || *target != self.listing || self.error.is_some())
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
        } else if self
            .primary_destination()
            .is_some_and(|location| !location.is_share())
        {
            "Open"
        } else {
            "Connect"
        }
    }

    pub(super) fn chosen(&self) -> Option<Location> {
        let value = self.address.value();
        Location::from_address(value)
            .ok()
            .or_else(|| Location::parse(value).ok().filter(Location::lists_servers))
    }

    pub(super) fn address_error(&self) -> Option<&'static str> {
        let value = self.address.value();
        let chosen = self.chosen();
        if chosen.is_none() {
            if value.contains('@') || value.is_empty() && self.rejected_credentials {
                return Some("Remove credentials from the address.");
            }
            if !value.is_empty() {
                return Some("Enter a server name or SMB path.");
            }
        }
        if self.error.is_some()
            && !self.location.lists_servers()
            && chosen.as_ref() == Some(&self.location)
        {
            return Some(if self.location.is_share() {
                "Can’t open this share."
            } else {
                "Can’t reach this server."
            });
        }
        None
    }

    // Follow the same URI through refreshes. Never redirect Enter onto a new row.
    pub(super) fn update_selection(&mut self, entries: &[Entry]) {
        self.selected = self
            .selected
            .and_then(|index| self.entries.get(index))
            .and_then(|old| entries.iter().position(|row| row.location == old.location));
    }

    pub(super) fn focus_address(&mut self, now: u64) {
        self.pointer = Default::default();
        self.scrollbar_drag = None;
        self.focus.goto(Focus::Address as usize, now);
        self.address.select_all();
    }

    pub(super) fn select(&mut self, index: usize, now: u64) {
        self.selected = Some(index);
        self.scroll.reveal(index, now);
        if self.entries[index].location.is_share() {
            let uri = self.entries[index].location.uri().to_owned();
            self.set_address(&uri);
        }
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
