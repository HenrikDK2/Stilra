use std::{borrow::Cow, io::ErrorKind};

use files_ops::network::Location;

use super::{Dialog, Phase, display_address};

impl Dialog {
    fn lists_servers(&self) -> bool {
        self.location.is_discovery() || self.location.uri() == "smb:///"
    }

    fn retrying(&self) -> bool {
        self.error.is_some() && self.address.value() == display_address(&self.location)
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

    pub(super) fn browser_message(&self) -> Cow<'_, str> {
        if let Some(error) = &self.error {
            return error.into();
        }

        match self.phase {
            Phase::Connecting if self.location.is_discovery() => {
                "Starting network discovery…".into()
            }
            Phase::Connecting => format!("Connecting to {}…", self.location.label()).into(),
            Phase::Listing if !self.lists_servers() => {
                format!("Loading shared folders from {}…", self.location.label()).into()
            }
            Phase::Listing => "Looking for servers… You can also enter an SMB address.".into(),
            _ if self.discovery.is_some() => {
                if self.entries.is_empty() {
                    "Looking for servers… Enter an SMB address if your server is not listed.".into()
                } else {
                    "Choose a server. New servers will appear as they are found.".into()
                }
            }
            _ if self.entries.is_empty() && self.lists_servers() => {
                "No servers found. Enter an SMB address or select Refresh.".into()
            }
            _ if self.entries.is_empty() => {
                "No shared folders found. Enter the full share address or select Refresh.".into()
            }
            _ if self.lists_servers() => {
                "Choose a server to view its shared folders.".into()
            }
            _ => "Choose a shared folder to connect.".into(),
        }
    }

    pub(super) fn authentication_title(&self) -> String {
        let server = std::iter::successors(Some(self.location.clone()), Location::parent)
            .find(|location| !location.is_share())
            .unwrap_or_else(|| self.location.clone());
        format!("Sign in to {}", server.label())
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
        ErrorKind::TimedOut => "The server did not respond. Check your connection, then Retry.",
        _ => "Could not load network locations. Check your connection, then Retry.",
    }
}
