//! Starting an installed or pinned app: the one path the dock and search share.

use std::{
    fmt,
    path::{Path, PathBuf},
};

use stilra_desktop_launch::is_app_image_file;

use crate::{DesktopEntry, Launch};

/// Why an entry cannot start.
#[derive(Debug, PartialEq, Eq)]
pub enum OpenError {
    /// The file the entry runs is not there.
    Missing(PathBuf),
    /// The entry has no usable `Exec`.
    NoCommand,
}

impl fmt::Display for OpenError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(out, "{} is missing", path.display()),
            Self::NoCommand => out.write_str("it has no command to run"),
        }
    }
}

impl std::error::Error for OpenError {}

pub(crate) fn is_pin(id: &str) -> bool {
    id.starts_with("stilra-pin-")
}

impl DesktopEntry {
    /// The file this entry runs, when its whole command is one absolute path.
    ///
    /// ```
    /// use stilra_desktop_entries::DesktopEntry;
    /// assert_eq!(DesktopEntry::default().program_file(), None);
    /// ```
    pub fn program_file(&self) -> Option<PathBuf> {
        if self.terminal {
            return None;
        }

        let [program] = <[String; 1]>::try_from(self.command(&[])?).ok()?;
        Some(PathBuf::from(program)).filter(|path| path.is_absolute())
    }

    /// Classifies the entry and prepares its start. A pin or AppImage starts the
    /// way [`Launch::program`] starts its file. Reads files: not on a UI thread.
    ///
    /// ```no_run
    /// let apps = stilra_desktop_entries::Applications::installed();
    /// if let Some(app) = apps.find("foot") {
    ///     app.open()?.spawn_independent()?;
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn open(&self) -> Result<Launch, OpenError> {
        if let Some(path) = self.program_file() {
            if !Path::exists(&path) {
                return Err(OpenError::Missing(path));
            }

            if is_pin(&self.id) || is_app_image_file(&path) {
                return Ok(Launch::program(&path).app_id(&self.id));
            }
        }

        self.launch_with_terminal(&[]).ok_or(OpenError::NoCommand)
    }
}
