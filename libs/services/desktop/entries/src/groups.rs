mod details;
pub use details::AppDetails;

use crate::{Applications, Launch};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One application and the window app IDs that resolve to it.
///
/// ```text
/// use stilra_desktop_entries::AppGroups;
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
/// ```text
/// use stilra_desktop_entries::AppGroups;
/// let mut apps = AppGroups::default();
/// let groups = apps.plan(&["foot"], &["foot", "firefox"]);
/// assert!(groups.iter().any(|group| group.ids.iter().any(|id| id == "foot")));
/// ```
pub struct AppGroups {
    applications: Applications,
    /// Window app ID to the desktop file ID it resolves to.
    resolved: HashMap<String, Option<String>>,
    entries: HashMap<String, Entry>,
    /// Keep a visible saved tile removable across catalog rescans.
    bookmarks: HashMap<String, AppGroup>,
}

struct Entry {
    name: String,
    startup_class: Option<String>,
    executable: Option<PathBuf>,
    program: Option<String>,
    plays_sound: bool,
    terminal: bool,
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
            entries: HashMap::new(),
            bookmarks: HashMap::new(),
        }
    }

    /// Visible bookmarks first, followed by remaining apps in window order.
    pub fn plan(&mut self, bookmarks: &[impl AsRef<str>], running: &[&str]) -> Vec<AppGroup> {
        self.plan_with_images(bookmarks, running, |_| None)
    }

    /// Groups running AppImages with a saved launcher for the observed executable path.
    /// ```
    /// use stilra_desktop_entries::AppGroups;
    /// let mut apps = AppGroups::default();
    /// let tiles = apps.plan_with_images(&["foot"], &["foot"], |_| None);
    /// ```
    pub fn plan_with_images<'a>(
        &mut self,
        bookmarks: &[impl AsRef<str>],
        running: &[&str],
        image: impl Fn(&str) -> Option<&'a Path>,
    ) -> Vec<AppGroup> {
        let saved: Vec<_> = bookmarks
            .iter()
            .filter_map(|id| {
                let id = id.as_ref();
                let resolved = self.resolve(id);
                let installed = resolved.is_some();
                let key = resolved.or_else(|| {
                    self.bookmarks
                        .get(id)
                        .map(|app| app.key.clone())
                        // perf-ok: small bounded `running`; linear scan beats building an index
                        .or_else(|| running.contains(&id).then(|| id.to_owned()))
                })?;

                Some((id, key, installed))
            })
            .collect();

        let slots = self.group(
            saved
                .iter()
                .map(|(_, key, installed)| (key.clone(), *installed)),
            running,
            image,
        );
        self.bookmarks = saved
            .into_iter()
            .filter_map(|(id, key, _)| {
                let mut slot = slots.iter().find(|slot| slot.key == key)?.clone();

                if slot.installed {
                    if let Some(class) = self.entries[&key].startup_class.as_ref()
                        // perf-ok: small bounded `ids`; linear scan beats building an index
                        && !slot.ids.contains(class)
                    {
                        slot.ids.push(class.clone());
                    }
                } else if let Some(previous) = self.bookmarks.get(id) {
                    slot.ids.clone_from(&previous.ids);
                }

                Some((id.to_owned(), slot))
            })
            .collect();

        slots
    }

    /// Use the first installed entry from each group as a bookmark.
    pub fn plan_defaults(&mut self, defaults: &[&[&str]], running: &[&str]) -> Vec<AppGroup> {
        self.bookmarks.clear();
        let keys: Vec<_> = defaults
            .iter()
            .filter_map(|group| group.iter().find_map(|id| self.resolve(id)))
            .map(|key| (key, true))
            .collect();

        self.group(keys, running, |_| None)
    }

    fn group<'a>(
        &mut self,
        keys: impl IntoIterator<Item = (String, bool)>,
        running: &[&str],
        image: impl Fn(&str) -> Option<&'a Path>,
    ) -> Vec<AppGroup> {
        let mut slots: Vec<AppGroup> = Vec::new();

        for (key, installed) in keys {
            // perf-ok: bounded by the configured dock bookmarks.
            if !slots.iter().any(|slot| slot.key == key) {
                slots.push(AppGroup {
                    name: self.name_of(&key),
                    key,
                    ids: Vec::new(),
                    bookmarked: true,
                    installed,
                });
            }
        }

        for app_id in running {
            let resolved = self.resolve(app_id);
            let installed = resolved.is_some();
            let pinned_image = image(app_id).and_then(|path| {
                slots.iter().find(|slot| {
                    slot.bookmarked
                        && self
                            .entries
                            .get(&slot.key)
                            .and_then(|entry| entry.executable.as_deref())
                            == Some(path)
                })
            });
            let key = pinned_image
                .map(|slot| slot.key.clone())
                .or(resolved)
                .unwrap_or_else(|| {
                    slots
                        .iter()
                        .filter(|slot| !slot.installed)
                        .find(|slot| {
                            self.bookmarks.values().any(|app| {
                                slot.key == app.key
                                    // perf-ok: small bounded `ids`; linear scan beats building an index
                                    && app.ids.iter().any(|id| id.eq_ignore_ascii_case(app_id))
                            })
                        })
                        .map_or_else(|| app_id.to_string(), |slot| slot.key.clone())
                });

            match slots.iter_mut().find(|slot| slot.key == key) {
                Some(slot) => slot.ids.push(app_id.to_string()),
                None => slots.push(AppGroup {
                    installed,
                    name: self.name_of(&key),
                    key,
                    ids: vec![app_id.to_string()],
                    bookmarked: false,
                }),
            }
        }

        slots
    }

    /// Prepare a dock launch from its desktop entry.
    pub fn launch(&self, key: &str) -> Option<Launch> {
        self.applications.find(key)?.launch(&[])
    }

    /// Resolves an app ID or WM_CLASS to its dock key.
    ///
    /// ```
    /// let mut apps = stilra_desktop_entries::AppGroups::default();
    /// let key = apps.app_key("example-editor");
    /// ```
    pub fn app_key(&mut self, app_id: &str) -> String {
        self.resolve(app_id).unwrap_or_else(|| {
            self.bookmarks
                .get(app_id)
                .map_or_else(|| app_id.to_owned(), |app| app.key.clone())
        })
    }

    /// Includes a temporary tile for an app that has not opened a window yet.
    ///
    /// ```
    /// let mut apps = stilra_desktop_entries::AppGroups::default();
    /// let mut tiles = apps.plan(&["foot"], &[]);
    /// apps.include_launch(&mut tiles, "example-editor");
    /// ```
    pub fn include_launch(&mut self, tiles: &mut Vec<AppGroup>, key: &str) {
        if tiles.iter().any(|tile| tile.key == key) {
            return;
        }

        let installed = self.resolve(key).is_some();
        tiles.push(AppGroup {
            key: key.to_owned(),
            name: self.name_of(key),
            ids: Vec::new(),
            bookmarked: false,
            installed,
        });
    }

    /// Rescans the installed applications after one was added, changed or removed.
    pub fn reload(&mut self) {
        self.applications = Applications::installed();
        self.resolved.clear();
        self.entries.clear();
    }

    fn resolve(&mut self, app_id: &str) -> Option<String> {
        if let Some(known) = self.resolved.get(app_id) {
            return known.clone();
        }

        let entry = self
            .applications
            .find(app_id)
            .or_else(|| self.applications.local_pin(app_id));
        let key = entry.as_ref().map(|entry| entry.id.clone());

        if let Some(entry) = entry {
            let executable = entry
                .command(&[])
                .and_then(|command| command.into_iter().next())
                .map(PathBuf::from)
                .filter(|path| path.is_absolute() && crate::is_app_image(path));
            let (plays_sound, terminal) = (entry.plays_sound(), entry.is_terminal_emulator());
            self.entries.insert(
                entry.id.clone(),
                Entry {
                    program: details::program_of(&entry),
                    plays_sound,
                    terminal,
                    name: entry.name,
                    startup_class: entry.startup_wm_class,
                    executable,
                },
            );
        }

        self.resolved.insert(app_id.to_string(), key.clone());

        key
    }

    /// Display name of tile `key`; the key itself without an entry.
    fn name_of(&self, key: &str) -> String {
        self.entries
            .get(key)
            .map(|entry| entry.name.clone())
            .or_else(|| {
                self.bookmarks
                    .values()
                    .find(|app| app.key == key)
                    .map(|app| app.name.clone())
            })
            .unwrap_or_else(|| key.to_string())
    }
}
