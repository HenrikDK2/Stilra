use super::{Rect, Row, Sidebar, layout::INSET, network};
use crate::app::App;
use std::path::Path;
use stilra_app::{SCROLL_FRAME_NS, wl::PointerEvent};
use stilra_sys::time::monotonic_ns;

impl Sidebar {
    pub(in crate::app) fn scroll_deadline(&self, now: u64) -> Option<u64> {
        self.driver.animating().then_some(now + SCROLL_FRAME_NS)
    }

    pub(in crate::app) fn stop_scroll(&mut self) {
        self.driver.grab(monotonic_ns());
    }

    pub(super) fn reveal(&mut self, area: Rect, index: usize, now: Option<u64>) {
        let max = self.layout(area).0;
        let Some((rect, _)) = self.rows(area).nth(index) else {
            return;
        };
        let top = rect.y - area.y + self.scroll.min(max);
        let bottom = top + rect.height;
        self.driver.reveal(
            &mut self.scroll,
            max,
            now.is_some(),
            now.unwrap_or_default(),
            |goal| goal.max(bottom - area.height + INSET).min(top - INSET),
        );
    }

    pub(super) fn advance_scroll(&mut self, area: Rect, now: u64, animate: bool) -> bool {
        if self.scroll == 0 && !self.driver.animating() {
            return false;
        }
        let before = self.scroll;
        let max = self.layout(area).0;
        let (_, more) = self.driver.tick(&mut self.scroll, max, animate, now);
        before != self.scroll || more
    }

    /// Follow a newly entered share once. Manual scrolling must remain possible afterward.
    pub(super) fn entered_share(&mut self, area: Rect, current: &Path) -> Option<usize> {
        let active = self.active_share(current);
        if active == self.active_mount.as_deref() {
            return None;
        }
        let active = active.map(Path::to_owned);
        self.active_mount = active;
        let root = self.active_mount.as_ref()?;
        self.rows(area).position(|(_, row)| match row {
            Row::Local(share) => share.path == *root,
            Row::Drive(drive) => network::is_share(drive) && drive.points.contains(root),
            _ => false,
        })
    }
}

impl App {
    pub(in crate::app) fn reveal_sidebar_focus(&mut self) {
        let area = self.layout.sidebar;
        self.input.sidebar_cursor = self.sidebar.keyboard_index(area, self.input.sidebar_cursor);
        self.sidebar
            .reveal(area, self.input.sidebar_cursor, self.animation_time());
        self.damage.add(area);
    }

    pub(in crate::app) fn scroll_sidebar(&mut self, event: PointerEvent) {
        self.set_keyboard_navigation(false);
        let area = self.layout.sidebar;
        let max = self.sidebar.layout(area).0;
        let animate = self.animation_time().is_some();
        let sidebar = &mut self.sidebar;
        if sidebar
            .driver
            .input(&mut sidebar.scroll, max, animate, event)
        {
            self.damage.add(area);
            self.refresh_main_feedback();
        }
    }
}

/// Resolve keyboard focus by destination when replies replace or reorder sidebar rows.
pub(in crate::app) enum Destination {
    Section(usize),
    Place(std::path::PathBuf),
    Browse,
    ShareFolder,
    Local(std::path::PathBuf),
    Saved(String),
    Bookmark(std::path::PathBuf),
    Device(Option<String>, Option<std::path::PathBuf>),
}

impl Destination {
    pub(super) fn from_row(row: Row<'_>) -> Self {
        match row {
            Row::Section(index, _) => Self::Section(index),
            Row::Place(place) => Self::Place(place.path.clone()),
            Row::Network => Self::Browse,
            Row::ShareFolder => Self::ShareFolder,
            Row::Local(share) => Self::Local(share.path.clone()),
            Row::Saved(saved) => Self::Saved(saved.entry.location.uri().to_owned()),
            Row::Bookmark(place) => Self::Bookmark(place.path.clone()),
            Row::Drive(drive) => Self::Device(drive.service.clone(), drive.points.first().cloned()),
        }
    }

    pub(super) fn index(&self, bar: &Sidebar, area: Rect) -> Option<usize> {
        bar.rows(area).position(|(_, row)| match (self, row) {
            (Self::Section(wanted), Row::Section(index, _)) => *wanted == index,
            (Self::Place(path), Row::Place(place))
            | (Self::Bookmark(path), Row::Bookmark(place)) => *path == place.path,
            (Self::Browse, Row::Network) | (Self::ShareFolder, Row::ShareFolder) => true,
            (Self::Local(path), Row::Local(share)) => *path == share.path,
            (Self::Saved(uri), Row::Saved(saved)) => uri == saved.entry.location.uri(),
            (Self::Device(Some(id), _), Row::Drive(drive)) => drive.service.as_ref() == Some(id),
            (Self::Device(None, Some(path)), Row::Drive(drive)) => drive.points.contains(path),
            _ => false,
        })
    }
}

impl App {
    pub(super) fn sidebar_destination(&self) -> Option<Destination> {
        if !self.input.sidebar_focused {
            return None;
        }
        let (_, row) = self
            .sidebar
            .rows(self.layout.sidebar)
            .nth(self.input.sidebar_cursor)?;
        Some(Destination::from_row(row))
    }

    pub(super) fn restore_sidebar_destination(&mut self, destination: Option<Destination>) {
        if let Some(destination) = destination {
            let area = self.layout.sidebar;
            if let Some(index) = destination.index(&self.sidebar, area) {
                self.input.sidebar_cursor = index;
            } else {
                self.input.sidebar_action = false;
                self.input.sidebar_cursor =
                    self.sidebar.keyboard_index(area, self.input.sidebar_cursor);
            }
            if self.input.keyboard_navigation() {
                self.reveal_sidebar_focus();
            }
        }
        self.drop_layout_changed();
        self.refresh_main_feedback();
    }
}
