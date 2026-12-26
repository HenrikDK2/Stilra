use std::path::Path;
use stilra_desktop_entries::{Applications, DesktopEntry, MimeGlobs, MimeHandlers};

pub struct Choices {
    pub mime: String,
    pub default: Option<DesktopEntry>,
    pub fallback: Option<DesktopEntry>,
    pub handlers: Vec<DesktopEntry>,
    pub all: Vec<DesktopEntry>,
    /// Editors to offer for the item; empty when none is installed.
    pub editors: Vec<DesktopEntry>,
}

impl Choices {
    pub fn load(path: &Path, editor: Option<&str>) -> Self {
        Self::resolve(path, editor, false)
    }

    pub(crate) fn resolve(path: &Path, editor: Option<&str>, opening: bool) -> Self {
        Self::with_catalog(path, editor, opening, Applications::installed())
    }

    pub(crate) fn with_catalog(
        path: &Path,
        editor: Option<&str>,
        opening: bool,
        applications: Applications,
    ) -> Self {
        let globs = MimeGlobs::installed();
        let mime = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| globs.lookup(name))
            .unwrap_or("application/octet-stream");
        let (handlers, fallback) = if opening {
            MimeHandlers::for_file(&applications, mime)
        } else {
            (MimeHandlers::installed(&applications, mime), None)
        };

        Self {
            mime: mime.to_owned(),
            default: handlers.default.cloned(),
            fallback: fallback.cloned(),
            handlers: handlers.apps.into_iter().cloned().collect(),
            editors: stilra_desktop_entries::editors(&applications, editor)
                .into_iter()
                .cloned()
                .collect(),
            all: applications.into_visible_commands(),
        }
    }
}
