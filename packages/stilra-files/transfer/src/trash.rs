//! Trash root discovery, location validation, emptying, and restore primitives.

pub mod empty;
pub mod location;
pub mod restore;

pub use empty::{Removal, TrashRoot, contains, empty_item, is_root, pending, roots};
pub use location::{
    TrashLocation, effective_uid, location, location_cached, shared_directory, trash_directory,
    validate, write_record,
};
pub use restore::restore;
