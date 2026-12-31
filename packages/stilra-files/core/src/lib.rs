//! File manager model and on-disk formats. No filesystem I/O.

pub mod bookmarks;
mod bytes;
mod entry;
pub mod folder_sizes;
mod history;
mod naming;
mod stamp;
mod undo;

pub use bytes::{bytes, write_bytes};
pub use entry::{Column, Entries, EntryId, Kind, SearchRow, Sort};
pub use history::History;
pub use naming::{conflict_names, trash_info};
pub use stamp::Stamp;
pub use undo::UndoLog;

/// Which part of a modal a surface draws: everything on the main surface when
/// no glass layer exists, else the scrim there and the card on the glass layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayLayer {
    All,
    Scrim,
    Card,
}

impl OverlayLayer {
    #[inline]
    pub fn scrim(self) -> bool {
        self != Self::Card
    }

    #[inline]
    pub fn card(self) -> bool {
        self != Self::Scrim
    }
}

#[cfg(test)]
#[path = "../benches/listing/edits.rs"]
mod edits;

#[test]
fn repeated_filter_edits_preserve_distinct_duplicate_basenames() {
    let mut entries = Entries::default();
    let ids = [2, 60000, 60001].map(|index| {
        entries
            .push(edits::duplicate_name(index).as_ref(), Kind::File)
            .unwrap()
    });
    for (query, expected) in edits::QUERIES.into_iter().zip([3, 3, 3, 2, 3]) {
        assert!(!query.is_empty());
        entries.view(Sort::default(), false, query);
        assert_eq!(entries.visible().len(), expected);
        if expected == 2 {
            assert!(entries.visible().contains(&ids[1]));
            assert!(entries.visible().contains(&ids[2]));
        }
    }
}
