use std::path::Path;

use super::{Launch, default_terminal};
use crate::{Applications, DesktopEntry, MimeGlobs, MimeHandlers};

impl DesktopEntry {
    /// Resolve an app's command, honoring its request for a terminal.
    ///
    /// ```no_run
    /// use stilra_desktop::Applications;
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
    /// use stilra_desktop::Launch;
    /// Launch::open_document(Path::new("/home/sam/notes.txt")).spawn_independent()?;
    /// # Ok::<(), std::io::Error>(())
    /// ```
    pub fn open_document(path: &Path) -> Self {
        if let Some(launch) = default_handler(path) {
            return launch;
        }

        Self::new("gio").arg("open").arg(path)
    }
}

fn default_handler(path: &Path) -> Option<Launch> {
    let globs;

    let mime = if path.is_dir() {
        "inode/directory"
    } else {
        globs = MimeGlobs::installed();
        globs.lookup(path.file_name()?.to_str()?)?
    };
    let applications = Applications::installed();
    let handlers = MimeHandlers::installed(&applications, mime);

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
                handlers.apps.first().copied()
            }
        })?
        .launch_with_terminal(&[path.to_str()?])
}
