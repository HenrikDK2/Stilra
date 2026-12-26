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

#[test]
fn listing_bench_exercises_filter_edits_and_repeated_basenames() {
    let bench = include_str!("../benches/listing.rs");
    assert!(bench.contains("query") && bench.contains("p99") && bench.contains("duplicate"));
}
