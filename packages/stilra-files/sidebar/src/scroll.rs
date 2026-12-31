use super::{Rect, Row, Sidebar, layout::INSET, network};
use std::path::Path;
use stilra_app::{SCROLL_FRAME_NS, wl::PointerEvent};
use stilra_sys::time::monotonic_ns;

impl Sidebar {
    pub fn scroll_deadline(&self, now: u64) -> Option<u64> {
        self.driver.animating().then_some(now + SCROLL_FRAME_NS)
    }

    pub fn stop_scroll(&mut self) {
        self.driver.grab(monotonic_ns());
    }

    pub fn scroll_input(&mut self, area: Rect, animate: bool, event: PointerEvent) -> bool {
        let max = self.layout(area).0;
        self.driver.input(&mut self.scroll, max, animate, event)
    }

    pub fn reveal(&mut self, area: Rect, index: usize, now: Option<u64>) {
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

    pub(crate) fn advance_scroll(&mut self, area: Rect, now: u64, animate: bool) -> bool {
        if self.scroll == 0 && !self.driver.animating() {
            return false;
        }
        let before = self.scroll;
        let max = self.layout(area).0;
        let (_, more) = self.driver.tick(&mut self.scroll, max, animate, now);
        before != self.scroll || more
    }

    /// Follow a newly entered share once. Manual scrolling must remain possible afterward.
    pub(crate) fn entered_share(&mut self, area: Rect, current: &Path) -> Option<usize> {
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

/// Resolve keyboard focus by destination when replies replace or reorder sidebar rows.
pub enum Destination {
    Section(usize),
    Place(std::path::PathBuf),
    Browse,
    Local(std::path::PathBuf),
    Saved(String),
    Bookmark(std::path::PathBuf),
    Device(Option<String>, Option<std::path::PathBuf>),
}

impl Destination {
    pub(crate) fn from_row(row: Row<'_>) -> Self {
        match row {
            Row::Section(index, _) => Self::Section(index),
            Row::Place(place) => Self::Place(place.path.clone()),
            Row::Network => Self::Browse,
            Row::Local(share) => Self::Local(share.path.clone()),
            Row::Saved(saved) => Self::Saved(saved.entry.location.uri().to_owned()),
            Row::Bookmark(place) => Self::Bookmark(place.path.clone()),
            Row::Drive(drive) => Self::Device(drive.service.clone(), drive.points.first().cloned()),
        }
    }

    pub(crate) fn index(&self, bar: &Sidebar, area: Rect) -> Option<usize> {
        bar.rows(area).position(|(_, row)| match (self, row) {
            (Self::Section(wanted), Row::Section(index, _)) => *wanted == index,
            (Self::Place(path), Row::Place(place))
            | (Self::Bookmark(path), Row::Bookmark(place)) => *path == place.path,
            (Self::Browse, Row::Network) => true,
            (Self::Local(path), Row::Local(share)) => *path == share.path,
            (Self::Saved(uri), Row::Saved(saved)) => uri == saved.entry.location.uri(),
            (Self::Device(Some(id), _), Row::Drive(drive)) => drive.service.as_ref() == Some(id),
            (Self::Device(None, Some(path)), Row::Drive(drive)) => drive.points.contains(path),
            _ => false,
        })
    }
}
