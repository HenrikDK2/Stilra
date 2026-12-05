mod input;
mod store;

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

use files_core::bookmarks::Bookmark;
use files_ops::{
    lanes::Priority,
    loader::{BookmarkResult, Task},
    places::Place,
};

use stilra_app::ui::{Brush, Rect, TextEdit, text::Style, widgets::MenuItem};

use super::{
    super::{App, menu::Command},
    Row, Sidebar,
};

use store::{Anchor, Edit};

const EDIT_TOKEN: u64 = u64::MAX - 4;

#[derive(Default)]
pub(in crate::app) struct Editor {
    pub reload: bool,
    drag: Option<input::Drag>,
    drop: Option<(usize, Rect)>,
    rename: Option<(PathBuf, TextEdit)>,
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

pub(in crate::app) fn menu_items(available: bool) -> &'static [MenuItem<'static>] {
    if available {
        &[
            MenuItem::Row("Open"),
            MenuItem::Row("Open in terminal"),
            MenuItem::Row("Rename"),
            MenuItem::Row("Remove from bookmarks"),
        ]
    } else {
        &[
            MenuItem::Row("Rename"),
            MenuItem::Row("Remove from bookmarks"),
        ]
    }
}

pub(in crate::app) fn menu_command(
    available: bool,
    index: usize,
    path: PathBuf,
) -> Option<Command> {
    Some(match (available, index) {
        (true, 0) => Command::Open(path),
        (true, 1) => Command::Terminal(Some(path)),
        (true, 2) | (false, 0) => Command::Bookmark(MenuAction::Rename, path),
        (true, 3) | (false, 1) => Command::Bookmark(MenuAction::Remove, path),
        _ => return None,
    })
}

impl Editor {
    pub fn writing(&self) -> bool {
        self.writing.is_some()
    }

    pub(super) fn paint_heading(&self, brush: &mut Brush, area: Rect, title: &str) {
        let line = area.inset(7);
        brush.label_left(title, Style::new(11, 550), line, brush.theme.text3);
        brush.caption(
            "+",
            Style::new(18, 550),
            add_button(area),
            brush.theme.text2,
        );
    }

    pub(super) fn paint_row(&self, brush: &mut Brush, area: Rect, place: &Place, current: &Path) {
        if let Some((path, edit)) = &self.rename
            && *path == place.path
        {
            let field = area.inset(3);
            let style = Style::new(13, 500);
            let value = edit.value();
            let selection = edit.selection();
            let left = brush
                .text
                .measure(&value[..selection.start], style)
                .min(field.width - 12);
            let right = brush
                .text
                .measure(&value[..selection.end], style)
                .min(field.width - 12);
            brush.painter.fill(field, 6, brush.theme.focus);
            brush.painter.fill(field.inset(1), 5, brush.theme.popover);
            brush.painter.fill(
                Rect::new(
                    field.x + 6 + left,
                    field.y + 4,
                    (right - left).max(1),
                    field.height - 8,
                ),
                0,
                brush.theme.soft,
            );
            brush.label_left(value, style, field.inset(6), brush.theme.text1);
        } else {
            super::places::paint_row(
                brush,
                area,
                place,
                current,
                if place.available { "▱" } else { "⊘" },
            );
        }
    }

    pub(super) fn paint_drop(&self, brush: &mut Brush) {
        if let Some((_, line)) = self.drop {
            brush.painter.fill(line, 1, brush.theme.focus);
        }
    }
}

fn add_button(area: Rect) -> Rect {
    Rect::new(area.right() - area.height, area.y, area.height, area.height)
}

impl Sidebar {
    fn bookmark_at(&self, area: Rect, index: usize) -> Option<&Place> {
        match self.rows(area).nth(index)?.1 {
            Row::Bookmark(place) => Some(place),
            _ => None,
        }
    }

    fn insertion(&self, area: Rect, (x, y): (i32, i32), reorder: bool) -> Option<(usize, Rect)> {
        if !area.contains(x, y) {
            return None;
        }

        let mut index = 0;

        for (rect, row) in self.rows(area) {
            let line = |y| Rect::new(rect.x, y - 1, rect.width, 2);

            match row {
                Row::Section(1, _) if rect.contains(x, y) => return Some((0, line(rect.bottom()))),
                Row::Bookmark(_) if rect.contains(x, y) => {
                    let after = y >= rect.center().1;
                    let edge = if after { rect.bottom() } else { rect.y };
                    return (reorder || y.abs_diff(edge) <= 8)
                        .then(|| (index + usize::from(after), line(edge)));
                }
                Row::Bookmark(_) => index += 1,
                _ => {}
            }
        }

        None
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
    pub(in crate::app) fn replace_places(&mut self, places: Vec<Place>, bookmarks: Vec<Place>) {
        let area = self.layout.sidebar;
        let path = self
            .sidebar
            .bookmark_at(area, self.input.sidebar_cursor)
            .filter(|_| self.input.sidebar_focused)
            .map(|place| place.path.clone());
        self.sidebar.places = places;
        self.sidebar.bookmarks = bookmarks;

        if let Some(path) = path {
            let index = self
                .sidebar
                .rows(area)
                .position(|(_, row)| matches!(row, Row::Bookmark(place) if place.path == path));
            self.input.sidebar_cursor = index
                .unwrap_or_else(|| self.sidebar.keyboard_index(area, self.input.sidebar_cursor));
        }

        self.trace.emit(format_args!(
            "files-bookmarks n={}",
            self.sidebar.bookmarks.len()
        ));
    }

    fn queue_bookmark(&mut self, edit: Edit) {
        let Some(file) = self.settings.bookmarks.clone() else {
            self.report("Bookmarks file unavailable".into());
            return;
        };

        if self.sidebar.edits.pending.len() >= 16 {
            self.report("Bookmark edit queue is full".into());
            return;
        }

        self.sidebar.edits.pending.push_back((file, edit));
        self.write_bookmark();
    }

    fn write_bookmark(&mut self) {
        let editor = &mut self.sidebar.edits;

        if editor.writing.is_none()
            && let Some((file, edit)) = editor.pending.pop_front()
        {
            let restoring = matches!(edit, Edit::Restore(..));
            let target = file.clone();
            let task = Task::BookmarkEdit(Box::new(move || edit.write(&target)));

            if self.lanes.load(EDIT_TOKEN, None, Priority::Visible, task) {
                editor.writing = Some((file, restoring));
            } else {
                self.report("Bookmark loader is busy".into());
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
                Err(error) => self.report(format!("Could not edit bookmarks: {error}")),
            }
        }

        self.queue_places();
        self.write_bookmark();
    }
}
