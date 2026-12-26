//! Applies one metadata reply batch to `Entries`, distinguishing pure removals
//! (which preserve exact remaining order) from changes that require re-sorting.

use std::{collections::HashMap, ffi::OsString};

use files_core::{Column, Entries, EntryId};
use files_ops::listing::Metadata;

pub(super) struct BatchOutcome {
    pub reorder: bool,
    pub removed: bool,
}

pub(super) struct BatchContext<'a> {
    pub column: Column,
    pub change: bool,
    pub scanning: bool,
    pub size_settled: bool,
    pub visible_rows: &'a HashMap<EntryId, usize>,
}

pub(super) enum RowEvent {
    Invalidate {
        companion: Option<EntryId>,
        id: Option<EntryId>,
        folder: bool,
    },
    DirectoryAdded,
}

pub(super) fn apply_metadata_rows(
    entries: &mut Entries,
    rows: Vec<(OsString, Option<Metadata>)>,
    ctx: BatchContext<'_>,
    mut on_event: impl FnMut(RowEvent),
    mut on_visible: impl FnMut(EntryId, usize, bool),
) -> BatchOutcome {
    let mut removed = Vec::new();
    let mut reorder =
        !ctx.scanning && !ctx.change && matches!(ctx.column, Column::Size | Column::Modified);

    for (name, data) in rows {
        let id = entries.find(&name);

        if ctx.change {
            let companion = crate::app::grid::companion_program(&name)
                .and_then(|program| entries.find(program));
            let folder = !ctx.size_settled
                && id
                    .is_some_and(|id| entries.kind(id).is_some_and(files_core::Kind::is_directory));
            on_event(RowEvent::Invalidate {
                companion,
                id,
                folder,
            });
        }

        let Some(data) = data else {
            if ctx.change
                && let Some(id) = id
            {
                removed.push(id);
            }
            continue;
        };

        if ctx.change
            && !ctx.size_settled
            && let Some(id) = id
            && entries.kind(id).is_some_and(files_core::Kind::is_directory)
        {
            reorder |= ctx.column == Column::Size && entries.size(id).is_some();
            entries.reset_directory_size(id);
        }

        let created = id.is_none();
        let Some(id) = id.or_else(|| entries.push(&name, data.kind)) else {
            continue;
        };

        if ctx.change && data.kind.is_directory() {
            on_event(RowEvent::DirectoryAdded);
        }

        reorder |= created || sort_key_changed(entries, id, &data, ctx.column, ctx.change);
        entries.set_kind(id, data.kind);
        let blank = entries.size(id).is_none();
        entries.set_metadata(id, data.size, data.modified);

        if let Some(&index) = ctx.visible_rows.get(&id) {
            on_visible(id, index, blank && entries.size(id).is_some());
        }
    }

    // Every name in a batch is different, so no later row needs these gone sooner.
    entries.remove_all(&removed);

    BatchOutcome {
        reorder,
        removed: !removed.is_empty(),
    }
}

pub(super) fn sort_key_changed(
    entries: &Entries,
    id: EntryId,
    data: &Metadata,
    column: Column,
    change: bool,
) -> bool {
    if entries.kind(id) != Some(data.kind) {
        return true;
    }
    change
        && match column {
            Column::Size => !data.kind.is_directory() && entries.size(id) != Some(data.size),
            Column::Modified => entries.modified(id) != data.modified,
            Column::Name | Column::Type => false,
        }
}
