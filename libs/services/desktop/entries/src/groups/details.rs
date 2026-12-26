//! What an installed entry says about a running app beyond its dock tile.

use super::AppGroups;
use crate::DesktopEntry;

/// What the installed entry of an app says about it, see [`AppGroups::details`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppDetails {
    /// Desktop file ID when the app is installed, else the window app ID.
    pub key: String,
    /// Display name from the desktop entry, else the key.
    pub name: String,
    /// `StartupWMClass`.
    pub class: Option<String>,
    /// File name of the program its `Exec` line starts.
    pub program: Option<String>,
    /// Its categories promise sound, see [`DesktopEntry::plays_sound`].
    pub plays_sound: bool,
    /// Other programs run inside its windows.
    pub terminal: bool,
}

impl AppGroups {
    /// Whether an installed entry answers to `app_id`.
    ///
    /// ```
    /// let mut apps = stilra_desktop_entries::AppGroups::default();
    /// assert!(!apps.is_installed("no-such-app"));
    /// ```
    pub fn is_installed(&mut self, app_id: &str) -> bool {
        !app_id.is_empty() && self.resolve(app_id).is_some()
    }

    /// Names and abilities of the app that `app_id` resolves to.
    ///
    /// ```
    /// let mut apps = stilra_desktop_entries::AppGroups::default();
    /// let app = apps.details("example-editor");
    /// ```
    pub fn details(&mut self, app_id: &str) -> AppDetails {
        let key = self.app_key(app_id);
        let entry = self.entries.get(&key);

        AppDetails {
            name: self.name_of(&key),
            class: entry.and_then(|entry| entry.startup_class.clone()),
            program: entry.and_then(|entry| entry.program.clone()),
            plays_sound: entry.is_some_and(|entry| entry.plays_sound),
            terminal: entry.is_some_and(|entry| entry.terminal),
            key,
        }
    }
}

/// The program an entry starts, unless that is only a launcher of the real one.
pub(super) fn program_of(entry: &DesktopEntry) -> Option<String> {
    const LAUNCHERS: &[&str] = &[
        "flatpak", "snap", "env", "sh", "bash", "java", "python", "python3", "electron", "wine",
        "steam",
    ];

    entry
        .command_basename()
        .filter(|name| !LAUNCHERS.contains(&name.as_str()) || *name == entry.id)
}
