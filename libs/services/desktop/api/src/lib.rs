//! Desktop key files and locale matching without icon decoding, D-Bus or application discovery.

#![forbid(unsafe_code)]

pub mod ini;
pub use stilra_icons_api::keyfile;
mod locale;
pub use locale::Locale;
