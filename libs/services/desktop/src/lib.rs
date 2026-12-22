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

pub use stilra_icons::keyfile;
mod app_child;
mod appimage;
mod appimage_icon;
mod appimage_run;
mod appimage_squashfs;
mod appimage_tar;
mod applications;
mod associations;
mod dirs;
mod entry;
mod exec;
pub mod file_picker;
mod groups;
pub mod ini;
mod launch;
mod locale;
mod mime;
mod mime_icon;
mod parents;
pub mod scope;
mod sessions;
pub use sessions::{STILRA_SESSION, wayland_sessions};

pub mod arithmetic;
pub mod search;

pub use app_child::AppChild;
pub use appimage::read_app_image_icon;
pub use applications::Applications;
pub use associations::{MimeHandlers, editors};
pub use dirs::{application_dirs, data_dirs, mime_dirs};
pub use entry::DesktopEntry;
pub use exec::exec_words;
pub use groups::{AppDetails, AppGroup, AppGroups};
pub use launch::{
    Children, ExecutableSearch, Launch, default_terminal, executable, is_app_image, is_executable,
    is_runnable_file,
};

mod icon_lookup;
pub use icon_lookup::icon_lookup;

pub use locale::Locale;
pub use mime::MimeGlobs;
pub use mime_icon::{FileCategory, FileType, file_category};
pub use parents::MimeParents;
mod pin;
pub use pin::DroppedApp;
