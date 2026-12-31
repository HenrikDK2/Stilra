use crate::Sections;
pub mod gap;
pub mod store;
mod writes;

use std::{collections::VecDeque, path::PathBuf};

use files_core::{EntryId, bookmarks::Bookmark};
use files_ops::places::Place;
use stilra_app::ui::{Brush, IconKind, Rect, TextEdit, text::Style, widgets::TextField};

use super::{Row, Sidebar};
pub use store::{Anchor, Edit};

pub const EDIT_TOKEN: u64 = u64::MAX - 4;

pub struct Drag {
    pub start: (i32, i32),
    pub source: DragSource,
    pub moved: bool,
}

pub enum DragSource {
    Folder(usize, EntryId, u64),
    Bookmark(PathBuf, Option<u32>),
}

#[derive(Default)]
pub struct Editor {
    pub reload: bool,
    pub drag: Option<Drag>,
    pub gap: gap::Gap,
    pub rename: Option<(PathBuf, TextEdit)>,
    pub undo: Option<(PathBuf, usize, Bookmark)>,
    pub pending: VecDeque<(PathBuf, Edit)>,
    pub writing: Option<(PathBuf, bool)>,
    rejected_until: Option<u64>,
}

#[derive(Clone, Copy)]
pub enum MenuAction {
    Add,
    Rename,
    Remove,
}

impl Editor {
    pub fn writing(&self) -> bool {
        self.writing.is_some() || !self.pending.is_empty()
    }

    pub(crate) fn paint_row(
        &self,
        brush: &mut Brush,
        area: Rect,
        place: &Place,
        selection: f32,
        tint: f32,
    ) {
        if let Some((path, edit)) = &self.rename
            && *path == place.path
        {
            TextField::new(Sections::label_area(area).inset(2))
                .style(Style::new(13, 400))
                .paint(brush, edit, true);
        } else {
            Sections::paint_icon_link_eased(
                brush,
                area,
                if place.available {
                    IconKind::Folder
                } else {
                    IconKind::DoNotDisturb
                },
                &place.name,
                super::places::link_state(place),
                (selection, 0, tint),
            );
        }
    }
}

impl Sidebar {
    pub fn bookmark_at(&self, area: Rect, index: usize) -> Option<&Place> {
        match self.rows(area).nth(index)?.1 {
            Row::Bookmark(place) => Some(place),
            _ => None,
        }
    }

    /// The insertion index (without the row being reordered) under the pointer.
    /// A dragged-in folder inserts only within 8 px of a row edge, so the row
    /// centre still means "drop into this folder"; a reorder uses both halves.
    /// Rows are the shifted ones, and the opened gap keeps its own slot.
    pub fn insertion(&self, area: Rect, (x, y): (i32, i32), reorder: bool) -> Option<usize> {
        if !area.contains(x, y) {
            return None;
        }

        if let Some(slot) = self.in_gap(area, (x, y)) {
            return Some(slot);
        }

        let (mut index, mut slot) = (0, 0);

        for (rect, row) in self.rows(area) {
            match row {
                Row::Section(super::BOOKMARKS, _) if rect.contains(x, y) => return Some(0),
                Row::Bookmark(_) => {
                    let hidden = self.edits.gap.hidden(index);
                    index += 1;

                    if hidden {
                        continue;
                    }

                    if rect.contains(x, y) {
                        let after = y >= rect.center().1;
                        let edge = if after { rect.bottom() } else { rect.y };
                        return (reorder || y.abs_diff(edge) <= 8)
                            .then_some(slot + usize::from(after));
                    }

                    slot += 1;
                }
                // The Devices heading right below the list appends, like the dock's end.
                Row::Section(super::DEVICES, _) if rect.contains(x, y) => return Some(slot),
                _ => {}
            }
        }

        None
    }

    /// Where an insertion slot lands in the saved list when `source` is moved.
    pub fn anchor_for(&self, slot: usize, source: Option<usize>) -> Option<Anchor> {
        self.anchor(slot + usize::from(source.is_some_and(|source| source <= slot)))
    }

    pub fn anchor(&self, index: usize) -> Option<Anchor> {
        if let Some(place) = self.bookmarks.get(index) {
            Some(Anchor {
                path: place.path.clone(),
                after: false,
            })
        } else {
            self.bookmarks.last().map(|place| Anchor {
                path: place.path.clone(),
                after: true,
            })
        }
    }
}
