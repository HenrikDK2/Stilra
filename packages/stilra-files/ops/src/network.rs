//! Network locations and bounded GVfs discovery. File operations use the local
//! path returned by the native mount service after a share is connected.

mod discovery;
mod listing;
mod local;
mod location;
mod uri;

use std::sync::{Arc, atomic::AtomicBool};

pub use listing::list;
pub use location::Location;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub location: Location,
}

pub struct Request {
    pub location: Location,
    pub stop: Arc<AtomicBool>,
}

#[cfg(test)]
mod scheme_tests;
#[cfg(test)]
mod tests;
