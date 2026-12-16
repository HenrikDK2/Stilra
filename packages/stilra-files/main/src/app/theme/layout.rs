//! Settings that size panes and set pointer timing.

use super::{
    super::{click, list, sidebar},
    Settings,
};

impl Settings {
    pub fn sidebar_edge(&self) -> i32 {
        self.sidebar_width.unwrap_or(sidebar::DEFAULT_WIDTH)
    }

    /// Applies a `details-widths`, `double-click` or `sidebar-width` key. `None` means the
    /// key belongs to another setting; `Some(false)` is a bad value.
    pub(super) fn layout_setting(&mut self, key: &str, value: &str) -> Option<bool> {
        Some(match key {
            "details-widths" => list::parse_widths(value)
                .map(|widths| self.details_widths = Some(widths))
                .is_some(),
            "double-click" => value
                .parse()
                .ok()
                .filter(|ms| click::RANGE_MS.contains(ms))
                .map(|ms| self.double_click_ms = ms)
                .is_some(),
            "sidebar-width" => value
                .parse()
                .ok()
                .filter(|width| sidebar::WIDTHS.contains(width))
                .map(|width| self.sidebar_width = Some(width))
                .is_some(),
            _ => return None,
        })
    }
}
