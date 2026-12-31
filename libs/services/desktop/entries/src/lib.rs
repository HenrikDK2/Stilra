//! Desktop entries, MIME associations, application groups and document launches.
#![forbid(unsafe_code)]

pub use stilra_desktop_api::{Locale, ini, keyfile};
mod app_child;
mod applications;
mod associations;
mod dirs;
mod entry;
mod exec;

mod groups;
mod launch;
mod mime;
mod mime_icon;
mod parents;
pub mod scope;
mod sessions;
pub use sessions::{STILRA_SESSION, wayland_sessions};

pub use app_child::AppChild;
pub use applications::Applications;
pub use associations::{MimeHandlers, editors};
pub use dirs::{application_dirs, data_dirs, mime_dirs};
pub use entry::DesktopEntry;
pub use exec::exec_words;
pub use groups::{AppDetails, AppGroup, AppGroups};
pub use launch::{Children, Launch, report_launch_failure, report_pin_failure};
pub use stilra_desktop_launch::*;

mod icon_lookup;
pub use icon_lookup::icon_lookup;

pub use mime::MimeGlobs;
pub use mime_icon::{FileCategory, FileType, file_category};
pub use parents::MimeParents;
mod open;
pub use open::OpenError;
mod pin;
pub use pin::DroppedApp;
mod pin_files;
mod pin_program;
mod pin_record;
pub use pin_files::{PinCheck, PinFiles, PinWatcher};
