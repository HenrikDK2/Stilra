use std::{
    collections::HashSet,
    env,
    fs::{self, OpenOptions},
    io,
    path::PathBuf,
};

use stilra_os_api::{AtomicWrite, xdg};

use crate::{Applications, DesktopEntry, MimeParents, application_dirs, ini};

mod exact;

const OCTET_STREAM: &str = "application/octet-stream";

/// Resolved MIME handlers, with the configured default first when available.
///
/// ```no_run
/// use stilra_desktop_entries::{Applications, MimeHandlers};
/// let applications = Applications::installed();
/// let handlers = MimeHandlers::installed(&applications, "text/plain");
/// println!("{:?}", handlers.default.map(|app| &app.name));
/// ```
pub struct MimeHandlers<'a> {
    pub default: Option<&'a DesktopEntry>,
    pub apps: Vec<&'a DesktopEntry>,
}

/// The text editors a file manager offers for files and folders.
///
/// A `preferred` desktop file ID (with or without `.desktop`) that names a launchable
/// entry is the only result, even when the entry is hidden from menus. Otherwise the
/// result lists visible `TextEditor` entries by name, with the `text/plain` default
/// first when it is one of them. Entries without an `Exec` never qualify, so an empty
/// result means there is nothing to open with.
///
/// ```no_run
/// use stilra_desktop_entries::{Applications, editors};
/// let applications = Applications::installed();
/// println!("{}", editors(&applications, None).len());
/// ```
pub fn editors<'a>(
    applications: &'a Applications,
    preferred: Option<&str>,
) -> Vec<&'a DesktopEntry> {
    let launchable = |entry: &&DesktopEntry| entry.exec.is_some() && !entry.hidden;

    if let Some(entry) = preferred
        .map(|id| id.strip_suffix(".desktop").unwrap_or(id))
        .and_then(|id| applications.entry(id))
        .filter(launchable)
    {
        return vec![entry];
    }

    let mut found: Vec<&DesktopEntry> = applications
        .visible()
        .into_iter()
        .filter(launchable)
        .filter(|entry| entry.categories.iter().any(|name| name == "TextEditor"))
        .collect();
    let default = MimeHandlers::installed(applications, "text/plain").default;

    if let Some(index) = default.and_then(|default| found.iter().position(|e| e.id == default.id)) {
        found[..=index].rotate_right(1);
    }

    found
}

impl<'a> MimeHandlers<'a> {
    /// Resolves handlers for `mime`, then for its parent types, most specific first.
    ///
    /// Entries for the exact type come before those of any parent. The default is the
    /// first one found while walking the type and its ancestors.
    pub fn installed(applications: &'a Applications, mime: &str) -> Self {
        Self::resolve(applications, mime, |_| true).0
    }

    /// Resolve available defaults and an optional exact-type fallback for file opening.
    /// Keep the fallback separate so it never looks like a saved preference.
    pub fn for_file(
        applications: &'a Applications,
        mime: &str,
    ) -> (Self, Option<&'a DesktopEntry>) {
        let (handlers, exact) = Self::resolve(applications, mime, DesktopEntry::available_for_file);
        let fallback = if handlers.default.is_none() && document_type(mime) {
            handlers.apps[..exact]
                .iter()
                .copied()
                .find(|app| app.accepts_document() && suits(app, mime))
        } else {
            None
        };

        (handlers, fallback)
    }

    fn resolve(
        applications: &'a Applications,
        mime: &str,
        available: impl Fn(&DesktopEntry) -> bool,
    ) -> (Self, usize) {
        let directories = application_dirs();
        let contents = association_files(&directories);
        let mut default = None;
        let mut apps: Vec<&DesktopEntry> = Vec::new();
        let mut seen = HashSet::new();

        let mut exact = 0;

        for kind in MimeParents::installed().chain(mime) {
            // `application/octet-stream` is every type's implicit ancestor. A default or
            // handler saved for unknown files must not capture images, PDFs and the rest.
            if kind == OCTET_STREAM && mime != OCTET_STREAM {
                continue;
            }

            let level = Self::level(applications, &contents, &kind, &available);

            if kind == mime {
                exact = level.apps.len();
            }

            default = default.or(level.default);

            for app in level.apps {
                if seen.insert(app.id.as_str()) {
                    apps.push(app);
                }
            }
        }

        if let Some(default) = default {
            apps.retain(|app| app.id != default.id);
            apps.insert(0, default);
        }

        (Self { default, apps }, exact)
    }

    /// Handlers configured for exactly one MIME type.
    fn level(
        applications: &'a Applications,
        contents: &[AssociationFile<'_>],
        mime: &str,
        available: &impl Fn(&DesktopEntry) -> bool,
    ) -> Self {
        let visible = applications.for_mime(mime);
        let mut defaults = Vec::new();
        let mut added = Vec::new();
        let mut decided = HashSet::new();

        let find = |id: &str| {
            applications
                .entry(id.strip_suffix(".desktop")?)
                .filter(|app| !app.hidden && app.exec.is_some())
        };

        for file in contents {
            let content = &file.content;
            defaults.extend(ids(content, "Default Applications", mime));

            let Some(earlier) = file.earlier_dirs else {
                continue;
            };
            let applies = |id: &str| {
                earlier.is_empty()
                    || find(id).is_some_and(|app| {
                        !earlier
                            .iter()
                            .any(|dir| app.path.parent() == Some(dir.as_path()))
                    })
            };

            for id in ids(content, "Removed Associations", mime) {
                if applies(&id) {
                    decided.insert(id);
                }
            }

            for id in ids(content, "Added Associations", mime) {
                if applies(&id) && decided.insert(id.clone()) {
                    added.push(id);
                }
            }
        }

        let default = defaults.iter().find_map(|id| {
            // perf-ok: small bounded `added`; linear scan beats building an index
            (!decided.contains(id) || added.contains(id))
                .then(|| find(id))
                .flatten()
                .filter(|app| available(app))
        });
        let mut apps: Vec<_> = default.into_iter().collect();
        let mut seen: HashSet<&str> = apps.iter().map(|app| app.id.as_str()).collect();
        let mut file_name = String::new();

        for app in added
            .iter()
            .filter_map(|id| find(id))
            .chain(visible.into_iter().filter(|app| {
                file_name.clear();
                file_name.push_str(&app.id);
                file_name.push_str(".desktop");
                app.exec.is_some() && !decided.contains(file_name.as_str())
            }))
        {
            if seen.insert(app.id.as_str()) {
                apps.push(app);
            }
        }

        Self { default, apps }
    }

    /// Sets the user's default and registers the entry for this MIME type.
    pub fn set_default(mime: &str, app: &DesktopEntry) -> io::Result<()> {
        let directory = xdg::config_home().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(&directory)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(".mimeapps.list.lock"))?;
        lock.lock()?;
        let path = directory.join("mimeapps.list");

        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };

        let id = format!("{}.desktop", app.id);

        if [mime, &id]
            .iter()
            .any(|value| value.contains(['\n', '\r', '=', ';']))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }

        let content = edit(&content, "Default Applications", mime, &id, true);
        let content = edit(&content, "Added Associations", mime, &id, true);
        let content = edit(&content, "Removed Associations", mime, &id, false);

        AtomicWrite::new(path).write(content.as_bytes())
    }
}

/// A text editor only claims text; for images, video and the like it is not an
/// inferred opener, even when its desktop entry lists the type.
pub(crate) fn suits(app: &DesktopEntry, mime: &str) -> bool {
    mime.starts_with("text/")
        || !app
            .categories
            .iter()
            .any(|category| category == "TextEditor" || category == "Development")
}

// Never infer a launch for executables, scripts, installers or unknown data.
fn document_type(mime: &str) -> bool {
    matches!(mime.split_once('/'), Some(("audio" | "image" | "video", _)))
        || matches!(
            mime,
            "text/plain"
                | "text/markdown"
                | "text/csv"
                | "text/tab-separated-values"
                | "text/html"
                | "text/rtf"
                | "application/rtf"
                | "application/pdf"
                | "application/epub+zip"
                | "application/msword"
                | "application/vnd.ms-excel"
                | "application/vnd.ms-powerpoint"
                | "application/vnd.oasis.opendocument.text"
                | "application/vnd.oasis.opendocument.presentation"
                | "application/vnd.oasis.opendocument.spreadsheet"
                | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        )
}

fn ids(content: &str, group: &str, mime: &str) -> Vec<String> {
    ini::parse_group(content, group, |key| key == mime)
        .and_then(|section| section.get(mime).map(ini::semicolon_list))
        .unwrap_or_default()
}

struct AssociationFile<'a> {
    content: String,
    // Desktop-specific lists set defaults only. Other lists can change
    // associations except for entries installed in higher-priority directories.
    earlier_dirs: Option<&'a [PathBuf]>,
}

fn association_files(directories: &[PathBuf]) -> Vec<AssociationFile<'_>> {
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let config_dirs = env::var_os("XDG_CONFIG_DIRS")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/etc/xdg".into());
    let mut files = Vec::new();
    let mut read = |path, earlier_dirs| {
        if let Ok(content) = fs::read_to_string(path) {
            files.push(AssociationFile {
                content,
                earlier_dirs,
            });
        }
    };

    for (index, dir) in xdg::config_home()
        .into_iter()
        .chain(env::split_paths(&config_dirs).filter(|path| path.is_absolute()))
        .map(|dir| (0, dir))
        .chain(directories.iter().cloned().enumerate())
    {
        for desktop in desktops
            .split(':')
            .filter(|name| !name.is_empty() && !name.contains('/'))
        {
            read(
                dir.join(format!("{}-mimeapps.list", desktop.to_ascii_lowercase())),
                None,
            );
        }

        read(dir.join("mimeapps.list"), Some(&directories[..index]));
    }

    files
}

fn edit(content: &str, group: &str, mime: &str, id: &str, insert: bool) -> String {
    use std::fmt::Write;

    let mut entries = ids(content, group, mime);
    entries.retain(|entry| entry != id);

    if insert {
        entries.insert(0, id.to_owned());
    }

    let mut result = String::new();
    let mut in_group = false;
    let mut found = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if let Some(section) = crate::keyfile::group(trimmed) {
            in_group = section == group;
            let _ = writeln!(result, "{line}");

            if in_group && !found {
                write_ids(&mut result, mime, &entries);
                found = true;
            }
        } else if !in_group
            || !trimmed
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == mime)
        {
            let _ = writeln!(result, "{line}");
        }
    }

    if !found && !entries.is_empty() {
        let _ = writeln!(result, "\n[{group}]");
        write_ids(&mut result, mime, &entries);
    }

    result
}

fn write_ids(result: &mut String, mime: &str, entries: &[String]) {
    use std::fmt::Write;

    if !entries.is_empty() {
        let _ = writeln!(result, "{mime}={};", entries.join(";"));
    }
}
