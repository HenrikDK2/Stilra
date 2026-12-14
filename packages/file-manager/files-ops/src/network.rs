//! Network locations and bounded GVfs discovery. File operations use the local
//! path returned by the native mount service after a share is connected.

mod listing;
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
mod tests;
