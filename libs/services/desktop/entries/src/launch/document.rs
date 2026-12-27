use std::{
    cell::RefCell,
    path::Path,
    time::{Duration, Instant},
};

use super::{Launch, default_terminal};
use crate::{Applications, DesktopEntry, MimeGlobs, MimeHandlers};

const XDG_CACHE_TTL: Duration = Duration::from_secs(30);

thread_local! {
    static XDG_CACHE: RefCell<Option<(Instant, MimeGlobs, Applications)>> = const { RefCell::new(None) };
}

impl DesktopEntry {
    /// Resolve an app's command, honoring its request for a terminal.
    ///
    /// ```no_run
    /// use stilra_desktop_entries::Applications;
    /// # fn main() { run(); }
    /// # fn run() -> Option<()> {
    /// if let Some(app) = Applications::installed().find("foot") {
    ///     app.launch_with_terminal(&[])?.spawn_independent().ok();
    /// }
    /// # Some(())
    /// # }
    /// ```
    pub fn launch_with_terminal(&self, targets: &[&str]) -> Option<Launch> {
        let mut argv = self.command(targets)?;

        if !self.takes_files() {
            argv.extend(targets.iter().map(|target| (*target).to_owned()));
        }

        let launch = if self.terminal {
            Launch::new(default_terminal()).arg("-e").args(argv)
        } else {
            Launch::from_argv(&argv)?
        };

        Some(launch.app_id(&self.id))
    }
}

impl Launch {
    /// Resolve the file type and its XDG default app. If a glob or handler is
    /// unavailable, delegate to GIO for content-based detection and opening.
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use stilra_desktop_entries::Launch;
    /// Launch::open_document(Path::new("/home/sam/notes.txt")).spawn_independent()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn open_document(path: &Path) -> Self {
        if let Some(launch) = default_handler(path) {
            return launch;
        }

        Self::new("gio").arg("open").arg("--").arg(path)
    }
}

fn default_handler(path: &Path) -> Option<Launch> {
    XDG_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let now = stilra_sys::time::instant();
        let refresh = cache
            .as_ref()
            .is_none_or(|(at, _, _)| now.duration_since(*at) >= XDG_CACHE_TTL);
        if refresh {
            *cache = Some((now, MimeGlobs::installed(), Applications::installed()));
        }
        let (_, globs, applications) = cache.as_ref().expect("cache populated");

        let mime = if path.is_dir() {
            "inode/directory"
        } else {
            globs.lookup(path.file_name()?.to_str()?)?
        };
        let (handlers, fallback) = MimeHandlers::for_file(applications, mime);

        handlers
            .default
            .or_else(|| {
                if mime == "inode/directory" {
                    handlers.apps.iter().copied().find(|app| {
                        app.categories
                            .iter()
                            .any(|category| category == "FileManager")
                    })
                } else {
                    fallback
                }
            })?
            .launch_with_terminal(&[path.to_str()?])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gio_fallback_includes_double_dash_for_leading_dash_filename() {
        let mut launch = Launch::open_document(Path::new("/tmp/-definitely-unknown-ext-xyz123"));
        let cmd = launch.command_mut();
        let args: Vec<_> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        if cmd.get_program() == "gio" {
            assert_eq!(args, ["open", "--", "/tmp/-definitely-unknown-ext-xyz123"]);
        }
    }
}
