use std::{
    cell::RefCell,
    path::Path,
    time::{Duration, Instant},
};

use super::{Launch, default_terminal};
use crate::OpenError;
use crate::{Applications, DesktopEntry, MimeGlobs, MimeHandlers, is_executable};
use stilra_desktop_launch::{is_app_image_file, looks_like_app_image};

const APP_IMAGE: &str = "application/vnd.appimage";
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
    /// Resolve the file type and its XDG default app. An executable AppImage without
    /// a handler runs itself, whatever its name; one that is not executable is refused. Anything else unknown goes to GIO
    /// for content-based detection and opening. Reads files and the app catalog.
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use stilra_desktop_entries::Launch;
    /// Launch::open_document(Path::new("/home/sam/notes.txt"))?.spawn_independent()?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn open_document(path: &Path) -> Result<Self, OpenError> {
        if let Some(launch) = default_handler(path, None) {
            return Ok(launch);
        }

        if looks_like_app_image(path) {
            // GIO would refuse it without a word, so say what to do instead.
            return if is_executable(path) {
                Ok(Self::program(path))
            } else {
                Err(OpenError::NotAllowed(path.to_owned()))
            };
        }

        Ok(Self::new("gio").arg("open").arg("--").arg(path))
    }

    /// Starts an app the user picked by its file, the same way from the dock and
    /// from search: an AppImage through the app registered for AppImages, if any,
    /// else the file itself, as it is. Reads files and the app catalog.
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use stilra_desktop_entries::Launch;
    /// Launch::program(Path::new("/home/sam/Editor")).spawn_independent()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn program(path: &Path) -> Self {
        if is_app_image_file(path)
            && let Some(launch) = default_handler(path, Some(APP_IMAGE))
        {
            return launch;
        }

        // Starting never changes a file's permissions. Pinning is what grants them.
        let mut launch = Self::file(path);
        launch.grant_app_image_execute = false;
        launch
    }
}

/// The handler for `mime`, or for the type the file's name says.
fn default_handler(path: &Path, mime: Option<&str>) -> Option<Launch> {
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

        let mime = match mime {
            Some(mime) => mime,
            None if path.is_dir() => "inode/directory",
            None => globs.lookup(path.file_name()?.to_str()?)?,
        };
        // An AppImage is also a squashfs or a program to MIME; an archive manager
        // registered for those must not capture it.
        if mime == APP_IMAGE {
            return MimeHandlers::exact_default(applications, mime)?
                .launch_with_terminal(&[path.to_str()?]);
        }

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
        let path = Path::new("/tmp/-definitely-unknown-ext-xyz123");
        let mut launch = Launch::open_document(path).unwrap();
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
