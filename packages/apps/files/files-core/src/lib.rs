//! File manager model and on-disk formats. No filesystem I/O.

pub mod bookmarks;
mod entry;
mod history;
mod naming;
mod undo;

pub use entry::{Column, Entries, EntryId, Kind, Sort};
pub use history::History;
pub use naming::{conflict_names, trash_info};
pub use undo::UndoLog;
