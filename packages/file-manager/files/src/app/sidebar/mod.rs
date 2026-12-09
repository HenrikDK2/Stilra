pub(super) mod bookmarks;
mod devices;
mod input;
mod places;

pub(super) use devices::gauge;

pub(super) const DEFAULT_WIDTH: i32 = 240;
/// Saved sidebar widths, in logical pixels.
pub(super) const WIDTHS: std::ops::RangeInclusive<i32> = 160..=480;
/// Pane width kept for the file list beside the sidebar.
pub(super) const LIST_MIN: i32 = 240;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use files_ops::{devices::Drive, loader::PlaceWatch, places::Place};
use stilra_app::ui::{Brush, Rect, interact::State, widgets::SectionList};

use stilra_sys::fs::Space;

pub(super) struct Sidebar {
    pub edits: bookmarks::Editor,
    pub width: i32,
    pub places: Vec<Place>,
    pub bookmarks: Vec<Place>,
    pub drives: Vec<Drive>,
    devices: devices::Devices,
    pub watched: Vec<PlaceWatch>,
    pub spaces: BTreeMap<PathBuf, Space>,
    sections: SectionList<3>,
    /// Choosing a folder: drives show no capacity readings, and their row keeps its height.
    pub browsing: bool,
}

impl Sidebar {
    pub fn with_width(width: i32) -> Self {
        Self {
            width,
            ..Self::default()
        }
    }
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            edits: bookmarks::Editor::default(),
            width: DEFAULT_WIDTH,
            places: Vec::new(),
            bookmarks: Vec::new(),
            drives: Vec::new(),
            devices: Default::default(),
            watched: Vec::new(),
            spaces: BTreeMap::new(),
            sections: SectionList::default(),
            browsing: false,
        }
    }
}

enum Row<'a> {
    Section(usize, &'static str),
    Place(&'a Place),
    Bookmark(&'a Place),
    Drive(&'a Drive),
}

const ROW_HEIGHT: i32 = 32;

impl super::App {
    pub(super) fn advance_sidebar(&mut self, now: u64) {
        if self.sidebar.sections.advance(now) {
            self.damage.add(self.layout.sidebar);
            self.refresh_main_feedback();
        }
    }
}

impl Sidebar {
    pub fn cursor_at(&self, area: Rect, at: (i32, i32)) -> Option<usize> {
        self.rows(area)
            .position(|(rect, _)| rect.contains(at.0, at.1))
    }

    pub fn pointer_target(&self, area: Rect, at: (i32, i32)) -> Option<Rect> {
        self.rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))
            .and_then(|(rect, row)| match row {
                Row::Section(..) => Some(rect),
                Row::Place(place)
                    if place.trash_count.is_some_and(|count| count > 0)
                        && places::empty_button(rect).contains(at.0, at.1) =>
                {
                    Some(places::empty_button(rect))
                }

                Row::Place(place) | Row::Bookmark(place) => place.available.then_some(rect),
                Row::Drive(drive) => self.devices.pointer_target(drive, &self.spaces, rect, at),
            })
    }

    fn rows(&self, area: Rect) -> impl Iterator<Item = (Rect, Row<'_>)> {
        self.paint_rows(area)
            .filter(|(rect, clip, _)| rect == clip)
            .map(|(rect, _, row)| (rect, row))
    }

    fn paint_rows(&self, area: Rect) -> impl Iterator<Item = (Rect, Rect, Row<'_>)> {
        let (top, places) = self.sections.layout(
            area,
            area.y + SectionList::<3>::TOP_INSET,
            (0, Row::Section(0, "Places")),
            (
                self.places.len() as i32 * ROW_HEIGHT,
                self.places.iter().map(Row::Place),
            ),
            |_| ROW_HEIGHT,
        );
        let (top, bookmarks) = self.sections.layout(
            area,
            top,
            (1, Row::Section(1, "Bookmarks")),
            (
                self.bookmarks.len() as i32 * ROW_HEIGHT,
                self.bookmarks.iter().map(Row::Bookmark),
            ),
            |_| ROW_HEIGHT,
        );
        let (_, devices) = self.sections.layout(
            area,
            top,
            (2, Row::Section(2, "Devices")),
            (
                self.drives
                    .iter()
                    .map(|drive| self.devices.height(drive))
                    .sum(),
                self.drives.iter().map(Row::Drive),
            ),
            |row| match row {
                Row::Drive(drive) => self.devices.height(drive),
                _ => unreachable!(),
            },
        );

        places.chain(bookmarks).chain(devices)
    }

    pub fn empty_trash_at(&self, area: Rect, at: (i32, i32)) -> bool {
        self.rows(area).any(|(rect, row)| {
            matches!(row, Row::Place(place) if place.trash_count.is_some_and(|count| count > 0))
                && places::empty_button(rect).contains(at.0, at.1)
        })
    }

    pub fn can_empty_trash(&self) -> bool {
        self.places
            .iter()
            .any(|place| place.trash_count.is_some_and(|count| count > 0))
    }

    pub fn offers_empty_trash(&self, path: &Path) -> bool {
        self.places
            .iter()
            .any(|place| place.path == path && place.trash_count.is_some_and(|count| count > 0))
    }

    pub fn click(&mut self, area: Rect, at: (i32, i32), now: Option<u64>) -> Option<PathBuf> {
        let (rect, row) = self
            .rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))?;
        match row {
            Row::Section(index, _) => {
                self.sections.toggle(index, now);
                None
            }
            Row::Place(place) | Row::Bookmark(place) => place.available.then(|| place.path.clone()),
            Row::Drive(drive) => {
                let (path, request) = self.devices.click(drive, &self.spaces, rect, at);
                self.devices.queue(request);
                path
            }
        }
    }

    pub fn target(&self, area: Rect, at: (i32, i32)) -> Option<PathBuf> {
        let (_, row) = self
            .rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))?;

        match row {
            Row::Place(place) | Row::Bookmark(place) => place.available.then(|| place.path.clone()),
            Row::Drive(drive) => devices::root(drive, &self.spaces).cloned(),
            _ => None,
        }
    }

    pub fn drop_target(&self, area: Rect, at: (i32, i32)) -> Option<(Rect, &Path, bool)> {
        let (rect, row) = self
            .rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))?;

        match row {
            Row::Place(place) | Row::Bookmark(place)
                if place.available && place.trash_count.is_none() =>
            {
                Some((rect, &place.path, false))
            }

            Row::Drive(drive) => Some((rect, devices::root(drive, &self.spaces)?, true)),
            _ => None,
        }
    }

    pub fn drive_at(&self, area: Rect, at: (i32, i32)) -> Option<&Drive> {
        self.rows(area).find_map(|(rect, row)| match row {
            Row::Drive(drive) if rect.contains(at.0, at.1) => Some(drive),
            _ => None,
        })
    }

    pub fn keyboard_index(&self, area: Rect, requested: usize) -> usize {
        requested.min(self.rows(area).count().saturating_sub(1))
    }

    pub fn keyboard_target(
        &mut self,
        area: Rect,
        index: usize,
        now: Option<u64>,
    ) -> Option<PathBuf> {
        let rect = self.rows(area).nth(index)?.0;
        let at = (rect.center().0, rect.y + 12);

        self.click(area, at, now)
    }

    pub fn empty_keyboard_target(&self, area: Rect, index: usize) -> bool {
        matches!(
            self.rows(area).nth(index),
            Some((_, Row::Place(place))) if place.trash_count.is_some_and(|count| count > 0)
        )
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        area: Rect,
        current: &Path,
        input: &super::Input,
        tint: &impl Fn(Rect) -> f32,
    ) {
        if !area.intersects(brush.painter.clip()) {
            return;
        }

        let clip = brush.painter.clip();
        let mut index = 0;

        for (rect, visible, row) in self.paint_rows(area) {
            let full = rect == visible;
            let focused = full
                && input.keyboard_active
                && input.sidebar_focused
                && input.sidebar_cursor == index;
            index += usize::from(full);

            if !visible.intersects(clip) {
                continue;
            }

            if !full {
                brush.painter.set_clip(visible.intersection(clip));
            }

            let strength = if full { tint(rect) } else { 0.0 };

            match row {
                Row::Section(section, title) => {
                    self.sections
                        .paint_heading(brush, rect, section, title, strength);
                }
                Row::Place(place) => places::paint(
                    brush,
                    rect,
                    place,
                    current,
                    State {
                        focus: focused && input.sidebar_action,
                        ..State::default()
                    },
                    (strength, tint(places::empty_button(rect))),
                ),
                Row::Bookmark(place) => self.edits.paint_row(brush, rect, place, current, strength),
                Row::Drive(drive) => devices::paint(
                    &self.devices,
                    brush,
                    rect,
                    drive,
                    (&self.spaces, current, self.browsing),
                    tint,
                ),
            }

            if focused && !input.sidebar_action {
                brush.painter.fill(
                    Rect::new(rect.x, rect.y + 5, 2, rect.height - 10),
                    1,
                    brush.theme.focus,
                );
            }

            if !full {
                brush.painter.set_clip(clip);
            }
        }

        self.edits.paint_drop(brush);

        // The outline runs from the heading row to the footer rule.
        brush.painter.line(
            Rect::new(area.right() - 1, area.y, 1, area.height),
            brush.theme.separator,
        );
    }

    pub fn current_space(&self, path: &Path) -> Option<(&str, Space)> {
        let drive = self
            .drives
            .iter()
            .find(|drive| drive.points.iter().any(|point| path.starts_with(point)))?;
        Some((
            devices::name(drive, &self.spaces),
            devices::sum(drive, &self.spaces)?,
        ))
    }
}
