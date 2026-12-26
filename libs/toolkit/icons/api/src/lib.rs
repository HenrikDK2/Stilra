//! Freedesktop keyfile syntax shared by icon themes and desktop entry parsers.

mod desktop;
pub use desktop::{AppIcons, Desktop};
pub mod keyfile;
