//! Desktop entries and key files: app ID to `.desktop`, `Exec` field codes, localized names,
//! `StartupWMClass`, `NoDisplay`, and file name to MIME type.
//!
//! Standard library plus `stilra-os` and `stilra-sys` (new sessions for launches).
//! Nothing here reads a directory before the first query.
//!
//! ```no_run
//! use stilra_desktop::{Applications, MimeGlobs};
//!
//! let globs = MimeGlobs::installed();
//! let mime = globs.lookup("notes.md").unwrap_or("application/octet-stream");
//!
//! let applications = Applications::installed();
//! let handlers = applications.for_mime(mime);
//!
//! if let Some(command) = handlers.first().and_then(|app| app.command(&["/tmp/notes.md"])) {
//!     std::process::Command::new(&command[0]).args(&command[1..]).spawn().unwrap();
//! }
//! ```

#![forbid(unsafe_code)]

pub mod arithmetic;
pub use stilra_desktop_entries::*;
pub use stilra_desktop_picker::file_picker;
pub use stilra_desktop_search::search;
