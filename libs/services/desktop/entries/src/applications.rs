//! Installed applications: app ID to `.desktop` entry, menus, and MIME handlers.

use super::{DesktopEntry, Locale, dirs};
use std::{
    borrow::Borrow,
    cell::OnceCell,
    collections::HashSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

struct File {
    stem: String,
    lowercase_stem: String,
    path: PathBuf,
}

/// The installed `.desktop` files. File names are listed once; contents are read per
/// lookup, or all at once the first time a query needs every entry.
///
/// ```no_run
/// use stilra_desktop_entries::Applications;
///
/// let applications = Applications::installed();
///
/// // Window app ID to entry: file name, then StartupWMClass.
/// let entry = applications.find("firefox").unwrap();
/// println!("{} -> {:?}", entry.name, entry.command(&["https://example.org"]));
///
/// // "Open with" candidates and menu entries.
/// let editors = applications.for_mime("text/plain");
/// let menu = applications.visible();
/// ```
pub struct Applications {
    files: Vec<File>,
    locale: Locale,
    /// Every entry, parsed on first use; shadowed IDs dropped.
    parsed: OnceCell<Vec<DesktopEntry>>,
}

impl Applications {
    /// The XDG application directories with the locale from the environment.
    pub fn installed() -> Self {
        Self::scan(&dirs::application_dirs())
    }

    /// Lists `dirs` in priority order. An ID in an earlier directory shadows later ones.
    pub fn scan(dirs: &[PathBuf]) -> Self {
        Self::scan_with(dirs, |_| {})
    }

    pub fn scan_with(dirs: &[PathBuf], mut nested: impl FnMut(&Path)) -> Self {
        let mut files = Vec::new();
        for root in dirs {
            let mut seen = HashSet::new();
            let mut pending = vec![root.clone()];
            while let Some(dir) = pending.pop() {
                if &dir != root {
                    nested(&dir);
                }
                let Ok(meta) = fs::metadata(&dir) else {
                    continue;
                };
                if !seen.insert((meta.dev(), meta.ino())) {
                    continue;
                }
                let Ok(listing) = fs::read_dir(&dir) else {
                    continue;
                };
                let start = pending.len();
                for file in listing.flatten() {
                    let path = file.path();
                    if file
                        .file_type()
                        .is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && path.is_dir())
                    {
                        pending.push(path);
                        continue;
                    }
                    if let Some(stem) = path
                        .strip_prefix(root)
                        .ok()
                        .and_then(Path::to_str)
                        .and_then(|name| name.strip_suffix(".desktop"))
                    {
                        let stem = stem.replace('/', "-");
                        files.push(File {
                            lowercase_stem: stem.to_lowercase(),
                            stem,
                            path,
                        });
                    }
                }
                // Visit flat entries before nested collisions, then children by name.
                pending[start..].sort_unstable_by(|a, b| b.cmp(a));
            }
        }

        // Directory listings are unordered; keep lookups deterministic.
        files.sort_by(|left, right| left.stem.cmp(&right.stem));

        Self {
            files,
            locale: Locale::from_env(),
            parsed: OnceCell::new(),
        }
    }

    /// Every `.desktop` file found by the scan, shadowed ones included.
    pub fn desktop_paths(&self) -> impl Iterator<Item = &Path> {
        self.files.iter().map(|file| file.path.as_path())
    }

    /// The entry for a window's `app_id`: exact file name, then case-insensitive, then
    /// reverse-DNS suffix (`org.x.Name`), then `StartupWMClass` and `Exec` basename.
    pub fn find(&self, app_id: &str) -> Option<DesktopEntry> {
        match self.find_file(app_id) {
            Some(file) => DesktopEntry::load_as(&file.path, &file.stem, &self.locale),
            None => self
                .find_by_wm_class(app_id)
                .or_else(|| {
                    self.entries().iter().find(|entry| {
                        entry
                            .command_basename()
                            .is_some_and(|name| name.eq_ignore_ascii_case(app_id))
                    })
                })
                .cloned(),
        }
    }

    /// The `Icon=` value of the entry for `app_id`.
    pub fn icon_name(&self, app_id: &str) -> Option<String> {
        self.find(app_id)?.icon
    }

    /// Loads a user launcher added since this catalog was scanned.
    ///
    /// ```no_run
    /// let apps = stilra_desktop_entries::Applications::installed();
    /// let icon = apps.user_entry("my-launcher").and_then(|entry| entry.icon);
    /// ```
    pub fn user_entry(&self, app_id: &str) -> Option<DesktopEntry> {
        use std::path::Component;

        let mut components = Path::new(app_id).components();
        let Some(Component::Normal(id)) = components.next() else {
            return None;
        };

        if components.next().is_some() || id != app_id {
            return None;
        }

        let file = stilra_os_api::xdg::data_home()?
            .join("applications")
            .join(format!("{app_id}.desktop"));

        DesktopEntry::load(&file, &self.locale)
    }

    /// Entries a menu lists (no `NoDisplay`, no `Hidden`), sorted by name.
    pub fn visible(&self) -> Vec<&DesktopEntry> {
        sorted_visible(self.entries().iter())
    }

    /// Menu and search candidates. An Exec line is display metadata here,
    /// not an assertion that the command can be run.
    pub fn visible_commands(&self) -> impl Iterator<Item = &DesktopEntry> {
        commands(self.entries().iter()).into_iter()
    }

    /// Move the same menu candidates out of this catalog for an owned picker.
    /// No entry is reparsed or cloned after the first full catalog query.
    pub fn into_visible_commands(self) -> Vec<DesktopEntry> {
        self.entries();
        commands(
            self.parsed
                .into_inner()
                .expect("entries initialized")
                .into_iter(),
        )
    }

    /// Visible entries that list `mime` in `MimeType`, sorted by name.
    pub fn for_mime(&self, mime: &str) -> Vec<&DesktopEntry> {
        let mut entries = self.visible();
        entries.retain(|entry| entry.mime_types.iter().any(|listed| listed == mime));

        entries
    }

    /// Looks up a MIME association's exact desktop file ID, without the suffix.
    pub(crate) fn entry(&self, id: &str) -> Option<&DesktopEntry> {
        let entries = self.entries();
        entries
            .binary_search_by(|entry| entry.id.as_str().cmp(id))
            .ok()
            .map(|index| &entries[index])
    }

    fn entries(&self) -> &[DesktopEntry] {
        self.parsed.get_or_init(|| {
            let mut entries: Vec<DesktopEntry> = self
                .files
                .iter()
                .filter_map(|file| DesktopEntry::load_as(&file.path, &file.stem, &self.locale))
                .collect();
            entries.dedup_by(|later, earlier| later.id == earlier.id);

            entries
        })
    }

    /// Only the dock uses a local copy's original ID, after normal lookup
    /// failed. Two launchers with the same original ID are ambiguous.
    pub(crate) fn local_pin(&self, app_id: &str) -> Option<DesktopEntry> {
        let mut matches = self.entries().iter().filter(|entry| {
            entry.pin_source_id.as_deref() == Some(app_id)
                && entry.id.starts_with("stilra-pin-")
                && entry.startup_wm_class.is_none()
                && !entry.hidden
        });
        let entry = matches.next()?;
        matches.next().is_none().then(|| entry.clone())
    }

    fn find_by_wm_class(&self, class: &str) -> Option<&DesktopEntry> {
        let lowercase = class.to_lowercase();

        self.entries().iter().find(|entry| {
            let declared = entry.startup_wm_class.as_deref();

            declared.is_some_and(|declared| declared.to_lowercase() == lowercase)
        })
    }

    fn find_file(&self, app_id: &str) -> Option<&File> {
        // `files` is stably sorted by stem: the first exact match sits at the partition point.
        let first = self
            .files
            .partition_point(|file| file.stem.as_str() < app_id);

        if let Some(file) = self.files.get(first).filter(|file| file.stem == app_id) {
            return Some(file);
        }

        let lowercase = app_id.to_lowercase();
        let suffix = format!(".{lowercase}");
        let matchers: [&dyn Fn(&File) -> bool; 2] =
            [&|file| file.lowercase_stem == lowercase, &|file| {
                file.lowercase_stem.ends_with(&suffix)
            }];

        matchers
            .iter()
            .find_map(|matches| self.files.iter().find(|file| matches(file)))
    }
}

fn commands<T: Borrow<DesktopEntry>>(entries: impl Iterator<Item = T>) -> Vec<T> {
    sorted_visible(entries.filter(|entry| entry.borrow().exec.is_some()))
}

fn sorted_visible<T: Borrow<DesktopEntry>>(entries: impl Iterator<Item = T>) -> Vec<T> {
    let mut entries: Vec<T> = entries
        .filter(|entry| entry.borrow().is_visible())
        .collect();
    entries.sort_by_cached_key(|entry| entry.borrow().name.to_lowercase());
    entries
}
