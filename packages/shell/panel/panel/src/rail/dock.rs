//! The app section's model: bookmarked apps that are installed, then running apps.
//!
//! Apps resolve through installed `.desktop` files (`stilra-desktop`); nothing here is
//! hard-coded except the default bookmark candidates.

use std::collections::HashMap;
use stilra_desktop::{Applications, Children};

/// Default bookmarks: the first installed entry of each group.
const DEFAULT_GROUPS: [&[&str]; 3] = [
    // Terminal.
    &[
        "foot",
        "kitty",
        "alacritty",
        "org.wezfurlong.wezterm",
        "wezterm",
    ],
    // Browser.
    &[
        "firefox",
        "chromium",
        "google-chrome",
        "brave-browser",
        "org.mozilla.firefox",
    ],
    // File manager.
    &[
        "files",
        "org.gnome.Nautilus",
        "thunar",
        "org.kde.dolphin",
        "pcmanfm",
        "nemo",
    ],
];

/// One tile of the app section.
#[derive(Clone, Debug, PartialEq)]
pub struct AppSlot {
    /// Desktop file ID when the app is installed, else the window app ID.
    pub key: String,
    /// Display name from the desktop entry, else the key.
    pub name: String,
    /// Window app IDs that belong to this tile.
    pub ids: Vec<String>,
    pub bookmarked: bool,
    /// An installed entry exists, so a click can start the app.
    pub installed: bool,
}

pub struct Dock {
    applications: Applications,
    /// Window app ID to the desktop file ID it resolves to.
    resolved: HashMap<String, Option<String>>,
    /// Desktop file ID to its display name.
    names: HashMap<String, String>,
    children: Children,
}

impl Dock {
    pub fn new() -> Self {
        Self::with_applications(Applications::installed())
    }

    pub fn with_applications(applications: Applications) -> Self {
        Self {
            applications,
            resolved: HashMap::new(),
            names: HashMap::new(),
            children: Children::default(),
        }
    }

    /// Bookmarks first, then running apps no bookmark covers, in window order.
    /// `bookmarks` is the configured list; `None` picks the defaults.
    pub fn plan(&mut self, bookmarks: Option<&[String]>, running: &[&str]) -> Vec<AppSlot> {
        let mut slots: Vec<AppSlot> = Vec::new();

        for key in self.bookmark_keys(bookmarks) {
            if !slots.iter().any(|slot| slot.key == key) {
                slots.push(AppSlot {
                    name: self.name_of(&key),
                    key,
                    ids: Vec::new(),
                    bookmarked: true,
                    installed: true,
                });
            }
        }

        for app_id in running {
            let key = self.resolve(app_id).unwrap_or_else(|| app_id.to_string());

            match slots.iter_mut().find(|slot| slot.key == key) {
                Some(slot) => slot.ids.push(app_id.to_string()),
                None => slots.push(AppSlot {
                    installed: self.resolve(app_id).is_some(),
                    name: self.name_of(&key),
                    key,
                    ids: vec![app_id.to_string()],
                    bookmarked: false,
                }),
            }
        }

        slots
    }

    /// Starts the installed app `key` detached. `false` when it has no entry or `Exec`, or
    /// the program does not start.
    pub fn launch(&mut self, key: &str) -> bool {
        let Some(mut launch) = self
            .applications
            .find(key)
            .and_then(|entry| entry.launch(&[]))
            .map(stilra_desktop::Launch::detached)
        else {
            return false;
        };

        match self.children.spawn(&mut launch) {
            Ok(_) => true,
            Err(error) => {
                eprintln!("panel: launch {key}: {error}");
                false
            }
        }
    }

    /// Rescans the installed applications after one was added, changed or removed.
    pub fn reload(&mut self) {
        self.applications = Applications::installed();
        self.resolved.clear();
        self.names.clear();
    }

    /// Collects exited launches; called on the minute tick.
    pub fn reap(&mut self) {
        self.children.reap();
    }

    fn bookmark_keys(&mut self, bookmarks: Option<&[String]>) -> Vec<String> {
        match bookmarks {
            Some(list) => list.iter().filter_map(|id| self.resolve(id)).collect(),
            None => DEFAULT_GROUPS
                .iter()
                .filter_map(|group| group.iter().find_map(|id| self.resolve(id)))
                .collect(),
        }
    }

    fn resolve(&mut self, app_id: &str) -> Option<String> {
        if let Some(known) = self.resolved.get(app_id) {
            return known.clone();
        }

        let entry = self.applications.find(app_id);
        let key = entry.as_ref().map(|entry| entry.id.clone());

        if let Some(entry) = entry {
            self.names.insert(entry.id, entry.name);
        }

        self.resolved.insert(app_id.to_string(), key.clone());

        key
    }

    /// Display name of tile `key`; the key itself without an entry.
    fn name_of(&self, key: &str) -> String {
        self.names
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }
}
