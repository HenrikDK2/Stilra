use crate::app::sidebar::Sections;
mod drag;
mod gap;
mod input;
mod pin;
mod store;

use std::{collections::VecDeque, path::PathBuf};

use files_core::bookmarks::Bookmark;
use files_ops::{
    lanes::Priority,
    loader::{BookmarkResult, Task},
    places::Place,
};

use stilra_app::ui::{Brush, IconKind, Rect, TextEdit, text::Style, widgets::TextField};

use super::{super::App, Row, Sidebar};

use store::{Anchor, Edit};

const EDIT_TOKEN: u64 = u64::MAX - 4;

#[derive(Default)]
pub(in crate::app) struct Editor {
    pub reload: bool,
    drag: Option<drag::Drag>,
    pub(in crate::app) gap: gap::Gap,
    pub(in crate::app) rename: Option<(PathBuf, TextEdit)>,
    undo: Option<(PathBuf, usize, Bookmark)>,
    pending: VecDeque<(PathBuf, Edit)>,
    writing: Option<(PathBuf, bool)>,
}

#[derive(Clone, Copy)]
pub(in crate::app) enum MenuAction {
    Add,
    Rename,
    Remove,
}

impl Editor {
    pub fn writing(&self) -> bool {
        self.writing.is_some() || !self.pending.is_empty()
    }

    pub(super) fn paint_row(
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
    fn bookmark_at(&self, area: Rect, index: usize) -> Option<&Place> {
        match self.rows(area).nth(index)?.1 {
            Row::Bookmark(place) => Some(place),
            _ => None,
        }
    }

    /// The insertion index (without the row being reordered) under the pointer.
    /// A dragged-in folder inserts only within 8 px of a row edge, so the row
    /// centre still means "drop into this folder"; a reorder uses both halves.
    /// Rows are the shifted ones, and the opened gap keeps its own slot.
    pub(super) fn insertion(&self, area: Rect, (x, y): (i32, i32), reorder: bool) -> Option<usize> {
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
    fn anchor_for(&self, slot: usize, source: Option<usize>) -> Option<Anchor> {
        self.anchor(slot + usize::from(source.is_some_and(|source| source <= slot)))
    }

    fn anchor(&self, index: usize) -> Option<Anchor> {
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

impl App {
    pub(in crate::app) fn replace_places(
        &mut self,
        places: Vec<Place>,
        bookmarks: Vec<Place>,
        saved: Vec<files_ops::network::Entry>,
    ) {
        let destination = self.sidebar_destination();
        self.sidebar.saved_shares = saved;
        self.sidebar.places = places;
        self.sidebar.bookmarks = bookmarks;
        self.sidebar.refresh_saved_shares();
        self.bookmarks_replaced();
        self.restore_sidebar_destination(destination);

        if let Some(trash) = self
            .sidebar
            .places
            .iter()
            .find(|place| place.trash_count.is_some())
        {
            self.trace
                .emit(format_args!("files-trash label={}", trash.name));
        }

        if !self.sidebar.can_empty_trash()
            && self.menu.as_ref().is_some_and(|menu| {
                matches!(
                    menu.data.kind,
                    super::super::menu::MenuKind::Place { empty_trash: true }
                )
            })
        {
            self.hide_menu();
        }

        self.trace.emit(format_args!(
            "files-bookmarks n={}",
            self.sidebar.bookmarks.len()
        ));
    }

    fn queue_bookmark(&mut self, edit: Edit) {
        let Some(file) = self.settings.bookmarks.clone() else {
            self.report("Bookmarks file unavailable".into());
            self.close_bookmark_gap();
            return;
        };

        if self.sidebar.edits.pending.len() >= 16 {
            self.report("Bookmark edit queue is full".into());
            self.close_bookmark_gap();
            return;
        }

        self.sidebar.edits.pending.push_back((file, edit));
        self.write_bookmark();
    }

    pub(in crate::app) fn write_bookmark(&mut self) {
        let editor = &mut self.sidebar.edits;

        if editor.writing.is_none()
            && let Some((file, edit)) = editor.pending.front().cloned()
        {
            let restoring = matches!(edit, Edit::Restore(..));
            let target = file.clone();
            let task = Task::BookmarkEdit(Box::new(move || edit.write(&target)));

            if self.lanes.load(EDIT_TOKEN, None, Priority::Visible, task) {
                editor.pending.pop_front();
                editor.writing = Some((file, restoring));
            } else {
                self.report("Bookmark loader is busy".into());
                self.close_bookmark_gap();
            }
        }
    }

    pub(in crate::app) fn bookmark_edited(&mut self, result: BookmarkResult) {
        if let Some((file, restoring)) = self.sidebar.edits.writing.take() {
            match result {
                Ok(removed) => {
                    if restoring {
                        self.sidebar.edits.undo = None;
                    }

                    if let Some((index, item)) = removed {
                        self.sidebar.edits.undo = Some((file, index, item));
                    }

                    self.trace.emit(format_args!("files-bookmark-saved"));
                }
                Err(error) => {
                    self.report(format!("Could not edit bookmarks: {error}"));
                    self.close_bookmark_gap();
                }
            }
        }

        self.queue_places();
        self.write_bookmark();
    }
}

#[test]
fn rejected_bookmark_remains_outstanding_on_close() {
    let mut editor = Editor::default();
    editor
        .pending
        .push_back(("/tmp/bookmarks".into(), Edit::Remove("/tmp/gone".into())));
    assert!(editor.writing());
}
