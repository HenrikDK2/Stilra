mod actions;
pub(super) mod bookmarks;
mod devices;
mod input;
mod layout;
mod network;
mod paint;
mod places;
mod scroll;
mod selection;
#[cfg(test)]
mod tests;

pub(super) use actions::Action;

pub(super) const DEFAULT_WIDTH: i32 = 240;
/// Saved sidebar widths, in logical pixels.
pub(super) const WIDTHS: std::ops::RangeInclusive<i32> = 160..=480;
/// Pane width kept for the file list beside the sidebar.
pub(super) const LIST_MIN: i32 = 240;

use std::{collections::BTreeMap, path::PathBuf};

use files_ops::{devices::Drive, loader::PlaceWatch, places::Place};
use stilra_app::{
    ScrollDriver,
    ui::{Rect, widgets::SectionList},
};

use stilra_sys::fs::Space;

type Sections = SectionList<4>;
const PLACES: usize = 0;
const NETWORK: usize = 1;
const BOOKMARKS: usize = 2;
const DEVICES: usize = 3;

pub(super) struct Sidebar {
    /// Local shares offer sharing management, unless a picker uses the window.
    pub sharing_menu: bool,
    pub edits: bookmarks::Editor,
    pub width: i32,
    pub places: Vec<Place>,
    pub bookmarks: Vec<Place>,
    pub drives: Vec<Drive>,
    local_shares: Vec<files_ops::devices::LocalShare>,
    pub saved_shares: Vec<files_ops::network::Entry>,
    visible_saved: Vec<network::Saved>,
    devices: devices::Devices,
    pub watched: Vec<PlaceWatch>,
    pub spaces: BTreeMap<PathBuf, Space>,
    sections: Sections,
    scroll: i32,
    driver: ScrollDriver,
    active_mount: Option<PathBuf>,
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
            local_shares: Vec::new(),
            saved_shares: Vec::new(),
            visible_saved: Vec::new(),
            devices: Default::default(),
            watched: Vec::new(),
            spaces: BTreeMap::new(),
            sections: Sections::default(),
            scroll: 0,
            driver: ScrollDriver::default(),
            active_mount: None,
            browsing: false,
            sharing_menu: true,
            selection: selection::Selection::default(),
        }
    }
}

#[derive(Clone, Copy)]
enum Row<'a> {
    Section(usize, &'static str),
    Place(&'a Place),
    Network,
    Local(&'a files_ops::devices::LocalShare),
    Saved(&'a network::Saved),
    Bookmark(&'a Place),
    Drive(&'a Drive),
}

pub(super) const ROW_HEIGHT: i32 = 32;

impl super::App {
    pub(super) fn advance_sidebar(&mut self, now: u64) {
        let animate = self.settings.animations == super::theme::Animations::On;
        let current = self.navigation.history.path();
        let sidebar = &mut self.sidebar;
        let area = self.layout.sidebar;
        let entered = sidebar.entered_share(area, current);
        let paths =
            sidebar
                .places
                .iter()
                .chain(&sidebar.bookmarks)
                .map(|place| place.path.as_path())
                .chain(
                    sidebar
                        .local_shares
                        .iter()
                        .map(|share| share.path.as_path()),
                )
                .chain(sidebar.drives.iter().filter_map(|drive| {
                    devices::root(drive, &sidebar.spaces).map(PathBuf::as_path)
                }));
        let selected = sidebar.active_mount.as_deref().unwrap_or(current);
        let easing = sidebar.selection.advance(paths, selected, now, animate);

        if let Some(index) = entered {
            if self.input.sidebar_focused {
                self.input.sidebar_cursor = index;
                self.input.sidebar_action = false;
            }
            sidebar.reveal(area, index, animate.then_some(now));
            self.damage.add(area);
        }
        if sidebar.sections.advance(now) | sidebar.advance_scroll(area, now, animate) {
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
        if !area.contains(at.0, at.1) {
            return None;
        }
        self.rows(area)
            .position(|(rect, _)| rect.contains(at.0, at.1))
    }

    pub fn pointer_target(&self, area: Rect, at: (i32, i32)) -> Option<Rect> {
        if !area.contains(at.0, at.1) {
            return None;
        }
        self.rows(area)
            .find(|(rect, _)| rect.contains(at.0, at.1))
            .and_then(|(rect, row)| match row {
                Row::Section(..) => Some(rect),
                Row::Network | Row::Local(_) | Row::Saved(_) => Some(rect),
                Row::Place(place)
                    if place.trash_count.is_some_and(|count| count > 0)
                        && places::empty_button(rect).contains(at.0, at.1) =>
                {
                    Some(places::empty_button(rect))
                }

                Row::Place(place) | Row::Bookmark(place) => place.available.then_some(rect),
                Row::Drive(drive) if network::is_share(drive) => Some(rect),
                Row::Drive(drive) => {
                    self.devices
                        .pointer_target(drive, &self.spaces, layout::child(rect), at)
                }
            })
    }
}
