use crate::{Applications, Children, Launch};
use std::{collections::HashMap, io};

/// One application and the window app IDs that resolve to it.
///
/// ```
/// use stilra_desktop::AppGroups;
/// let groups = AppGroups::default().plan(&["foot"], &["example-editor"]);
/// assert_eq!(groups.last().unwrap().ids, ["example-editor"]);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct AppGroup {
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

/// Resolves installed entries, groups running apps and owns detached launches.
///
/// ```
/// use stilra_desktop::AppGroups;
/// let mut apps = AppGroups::default();
/// let groups = apps.plan(&["foot"], &["foot", "firefox"]);
/// assert!(groups.iter().any(|group| group.ids.iter().any(|id| id == "foot")));
/// ```
pub struct AppGroups {
    applications: Applications,
    /// Window app ID to the desktop file ID it resolves to.
    resolved: HashMap<String, Option<String>>,
    /// Desktop file ID to its display name.
    names: HashMap<String, String>,
    children: Children,
}

impl Default for AppGroups {
    fn default() -> Self {
        Self::with_applications(Applications::installed())
    }
}

impl AppGroups {
    pub fn with_applications(applications: Applications) -> Self {
        Self {
            applications,
            resolved: HashMap::new(),
            names: HashMap::new(),
            children: Children::default(),
        }
    }

    /// Installed bookmarks first, followed by remaining apps in window order.
    pub fn plan(&mut self, bookmarks: &[impl AsRef<str>], running: &[&str]) -> Vec<AppGroup> {
        let keys = bookmarks
            .iter()
            .filter_map(|id| self.resolve(id.as_ref()))
            .collect();

        self.group(keys, running)
    }

    /// Use the first installed entry from each group as a bookmark.
    pub fn plan_defaults(&mut self, defaults: &[&[&str]], running: &[&str]) -> Vec<AppGroup> {
        let keys = defaults
            .iter()
            .filter_map(|group| group.iter().find_map(|id| self.resolve(id)))
            .collect();

        self.group(keys, running)
    }

    fn group(&mut self, keys: Vec<String>, running: &[&str]) -> Vec<AppGroup> {
        let mut slots: Vec<AppGroup> = Vec::new();

        for key in keys {
            if !slots.iter().any(|slot| slot.key == key) {
                slots.push(AppGroup {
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
                None => slots.push(AppGroup {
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

    /// Starts the app detached. Returns false if the desktop entry or command is absent.
    pub fn launch(&mut self, key: &str) -> io::Result<bool> {
        let Some(mut launch) = self
            .applications
            .find(key)
            .and_then(|entry| entry.launch(&[]))
            .map(Launch::detached)
        else {
            return Ok(false);
        };

        self.children.spawn(&mut launch)?;

        Ok(true)
    }

    /// Rescans the installed applications after one was added, changed or removed.
    pub fn reload(&mut self) {
        self.applications = Applications::installed();
        self.resolved.clear();
        self.names.clear();
    }

    /// Collects exited launches.
    pub fn reap(&mut self) {
        self.children.reap();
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
