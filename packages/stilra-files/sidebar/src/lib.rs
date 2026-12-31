//! Sidebar navigation tree: places, network shares, bookmarks, and devices.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )
)]

mod actions;
pub mod bookmarks;
pub mod devices;
mod layout;
mod network;
mod paint;
mod places;
pub mod scroll;
mod selection;
#[cfg(test)]
mod tests;

pub use actions::{Action, ContextKind};
pub use paint::PaintState;
pub use scroll::Destination;

pub const DEFAULT_WIDTH: i32 = 240;
/// Saved sidebar widths, in logical pixels.
pub const WIDTHS: std::ops::RangeInclusive<i32> = 160..=480;
/// Pane width kept for the file list beside the sidebar.
pub const LIST_MIN: i32 = 240;
pub const ROW_HEIGHT: i32 = 32;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use files_ops::{devices::Drive, loader::PlaceWatch, places::Place};
use stilra_app::{
    ScrollDriver,
    ui::{Rect, widgets::SectionList},
};
use stilra_sys::fs::Space;

pub(crate) type Sections = SectionList<4>;
const PLACES: usize = 0;
const NETWORK: usize = 1;
const BOOKMARKS: usize = 2;
const DEVICES: usize = 3;

pub struct AdvanceOutcome {
    pub entered: Option<usize>,
    pub scroll_or_section: bool,
    pub damaged: bool,
}

pub struct Sidebar {
    /// Local shares offer sharing management, unless a picker uses the window.
    pub sharing_menu: bool,
    pub edits: bookmarks::Editor,
    pub width: i32,
    pub places: Vec<Place>,
    pub bookmarks: Vec<Place>,
    pub drives: Vec<Drive>,
    pub local_shares: Vec<files_ops::devices::LocalShare>,
    pub saved_shares: Vec<files_ops::network::Entry>,
    visible_saved: Vec<network::Saved>,
    pub devices: devices::Devices,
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

    pub fn advance(
        &mut self,
        area: Rect,
        current: &Path,
        now: u64,
        animate: bool,
    ) -> AdvanceOutcome {
        let entered = self.entered_share(area, current);
        let paths = self
            .places
            .iter()
            .chain(&self.bookmarks)
            .map(|place| place.path.as_path())
            .chain(self.local_shares.iter().map(|share| share.path.as_path()))
            .chain(
                self.drives
                    .iter()
                    .filter_map(|drive| devices::root(drive, &self.spaces).map(PathBuf::as_path)),
            );
        let selected = self.active_mount.as_deref().unwrap_or(current);
        let easing = self.selection.advance(paths, selected, now, animate);

        if let Some(index) = entered {
            self.reveal(area, index, animate.then_some(now));
        }

        let scroll_or_section =
            self.sections.advance(now) | self.advance_scroll(area, now, animate);
        let gap_easing = self.edits.gap.advance(now);
        let damaged = entered.is_some() || scroll_or_section || easing || gap_easing;

        AdvanceOutcome {
            entered,
            scroll_or_section,
            damaged,
        }
    }

    pub fn bookmark_row_at(&self, area: Rect, at: (i32, i32)) -> Option<(usize, PathBuf, bool)> {
        if !area.contains(at.0, at.1) {
            return None;
        }
        self.rows(area)
            .enumerate()
            .find_map(|(index, (rect, row))| match row {
                Row::Bookmark(place) if rect.contains(at.0, at.1) => {
                    Some((index, place.path.clone(), place.available))
                }
                _ => None,
            })
    }

    pub fn destination_at(&self, area: Rect, cursor: usize) -> Option<Destination> {
        let (_, row) = self.rows(area).nth(cursor)?;
        Some(Destination::from_row(row))
    }

    pub fn destination_index(&self, area: Rect, destination: &Destination) -> Option<usize> {
        destination.index(self, area)
    }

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
pub(crate) enum Row<'a> {
    Section(usize, &'static str),
    Place(&'a Place),
    Network,
    Local(&'a files_ops::devices::LocalShare),
    Saved(&'a network::Saved),
    Bookmark(&'a Place),
    Drive(&'a Drive),
}
