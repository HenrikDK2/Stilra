mod actions;
pub(super) mod bookmarks;
mod devices;
mod input;
mod places;
mod selection;

pub(super) use actions::Action;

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
    selection: selection::Selection,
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
            selection: selection::Selection::default(),
        }
    }
}

enum Row<'a> {
    Section(usize, &'static str),
    Place(&'a Place),
    Network,
    Bookmark(&'a Place),
    Drive(&'a Drive),
}

const ROW_HEIGHT: i32 = 32;

impl super::App {
    pub(super) fn advance_sidebar(&mut self, now: u64) {
        let animate = self.settings.animations == super::theme::Animations::On;
        let current = self.navigation.history.path().to_path_buf();
        let sidebar = &mut self.sidebar;
        let paths = sidebar
            .places
            .iter()
            .chain(&sidebar.bookmarks)
            .map(|place| place.path.clone())
            .chain(
                sidebar
                    .drives
                    .iter()
                    .filter_map(|drive| devices::root(drive, &sidebar.spaces).cloned()),
            );
        let easing = sidebar.selection.advance(paths, &current, now, animate);

        if sidebar.sections.advance(now) {
            self.damage.add(self.layout.sidebar);
            self.refresh_main_feedback();
        }

        if easing | self.sidebar.edits.gap.advance(now) {
            self.damage.add(self.layout.sidebar);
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
                Row::Network => Some(rect),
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
                (self.places.len() as i32 + 1) * ROW_HEIGHT,
                self.places
                    .iter()
                    .map(Row::Place)
                    .chain(std::iter::once(Row::Network)),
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

        // A dragged folder's gap pushes the rows after its slot down, easing open and closed.
        let len = self.bookmarks.len();
        let mut bookmark = 0;

        places
            .chain(bookmarks)
            .chain(devices)
            .map(move |(rect, clip, row)| {
                let shift = match &row {
                    Row::Bookmark(_) => {
                        bookmark += 1;
                        self.edits.gap.shift(bookmark - 1)
                    }
                    Row::Section(2, _) | Row::Drive(_) => self.edits.gap.shift(len),
                    _ => 0,
                };

                let moved = |rect: Rect| Rect::new(rect.x, rect.y + shift, rect.width, rect.height);

                (moved(rect), moved(clip), row)
            })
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
        let mut bookmark = 0;

        for (rect, visible, row) in self.paint_rows(area) {
            let full = rect == visible;
            let focused = full
                && input.keyboard_navigation()
                && input.sidebar_focused
                && input.sidebar_cursor == index;
            index += usize::from(full);
            // Counted before the clip test: skipped rows must not shift the numbering.
            let hidden = matches!(row, Row::Bookmark(_)) && {
                bookmark += 1;
                self.edits.gap.hidden(bookmark - 1)
            };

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
                    self.selection.amount(&place.path, current),
                    State {
                        focus: focused && input.sidebar_action,
                        ..State::default()
                    },
                    (strength, tint(places::empty_button(rect))),
                ),
                Row::Network => SectionList::<3>::paint_icon_link_eased(
                    brush,
                    rect,
                    stilra_app::ui::IconKind::Ethernet,
                    "Network",
                    State::default(),
                    (0.0, 0, strength),
                ),
                Row::Bookmark(place) => {
                    if !hidden {
                        let selection = self.selection.amount(&place.path, current);
                        self.edits
                            .paint_row(brush, rect, place, selection, strength);
                    }
                }
                Row::Drive(drive) => devices::paint(
                    &self.devices,
                    brush,
                    rect,
                    drive,
                    (&self.spaces, self.browsing),
                    (
                        devices::root(drive, &self.spaces)
                            .map_or(0.0, |root| self.selection.amount(root, current)),
                        tint,
                    ),
                ),
            }

            if focused && !hidden && !input.sidebar_action {
                self.sections.paint_focus(brush, rect);
            }

            if !full {
                brush.painter.set_clip(clip);
            }
        }

        self.paint_ghost(brush, area);

        // The outline runs from the heading row to the footer rule.
        brush.separator(Rect::new(area.right() - 1, area.y, 1, area.height));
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
