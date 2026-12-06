//! Placement of the adaptive tray and status groups.

use super::{Rail, Widget};
use crate::paint::RAIL_WIDTH;
use stilra_ui::Rect;

pub const GLYPH: i32 = 20;
const CELL: i32 = 28;
const PITCH: i32 = 30;
const GROUP_GAP: i32 = 4;
const MIN_TRAY_TOP: i32 = 100;
const COMPACT_THRESHOLD: usize = 7;

pub const CLOCK_HEIGHT: i32 = 48;
pub const CLOCK_BOTTOM: i32 = 12;

/// Ten icon slots (including the chevron), plus the keyboard layout label.
pub const SLOTS: usize = 11;

/// Up to three characters of a configured keyboard layout name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LayoutLabel([u8; 12]);

impl LayoutLabel {
    pub fn new(name: &str) -> Self {
        let end = name
            .char_indices()
            .nth(3)
            .map_or(name.len(), |(index, _)| index);
        let mut bytes = [0; 12];
        bytes[..end].copy_from_slice(&name.as_bytes()[..end]);

        Self(bytes)
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0)
            .unwrap_or_default()
            .trim_end_matches('\0')
    }
}

impl Rail {
    /// Packs the rail tail from the fixed clock up. Returns damage for both layouts
    /// when a cell moves, including dock tiles newly exposed or hidden.
    pub(crate) fn layout_indicators(&mut self) -> Option<Rect> {
        let tray_start = self.tray_start();
        let chevron = self.widgets.len() - 2;
        let status_start = chevron + 1 - SLOTS;
        let tray = &self.widgets[tray_start..tray_start + crate::tray::SLOTS];
        let tray_count = tray
            .iter()
            .take_while(|slot| !slot.kind.invisible())
            .count();
        let status_count = self.widgets[status_start..chevron]
            .iter()
            .filter(|slot| !slot.kind.invisible())
            .count();
        let compact = tray_count + status_count > COMPACT_THRESHOLD;
        let columns = if compact { 2 } else { 1 };
        let clock = self.widgets[chevron + 1].rect;
        let line = Rect::new(22, clock.y - 3, 28, 1);
        let chevron_top = line.y - GROUP_GAP - CELL;
        let status_bottom = chevron_top - GROUP_GAP;
        let status_top = status_bottom - rows(status_count, columns) * PITCH;
        let tray_bottom = status_top - GROUP_GAP;
        let capacity = ((tray_bottom - MIN_TRAY_TOP).max(0) / PITCH) as usize * columns;
        let visible_tray = tray_count.min(capacity);

        let tray_top = if visible_tray == 0 {
            status_top
        } else {
            tray_bottom - rows(visible_tray, columns) * PITCH
        };
        let old_top = self.tray_top;
        let mut moved = self.compact != compact || self.indicator_line != line;
        self.compact = compact;
        self.indicator_line = line;
        self.tray_top = tray_top;
        moved |= set_cell(&mut self.widgets[chevron], cell(chevron_top, 0, 1, 1));

        let mut position = 0;

        for slot in &mut self.widgets[status_start..chevron] {
            let rect = if slot.kind.invisible() {
                Rect::default()
            } else {
                let rect = cell(status_top, position, status_count, columns);
                position += 1;
                rect
            };

            moved |= set_cell(slot, rect);
        }

        for offset in 0..crate::tray::SLOTS {
            let index = tray_start + offset;

            let rect = if offset < visible_tray {
                cell(tray_top, offset, visible_tray, columns)
            } else {
                Rect::default()
            };

            moved |= set_cell(&mut self.widgets[index], rect);
        }

        let live_moved = self.reposition_live();
        let dock_changed = self.fit_dock();

        if !moved && !live_moved && !dock_changed {
            return None;
        }

        // A stationary pointer must never activate the cell that moved under it.
        if let Some(index) = self.pointer.hovered().filter(|&index| index >= tray_start) {
            self.pointer.forget(index);
        }

        if let Some(index) = self.pointer.pressed().filter(|&index| index >= tray_start) {
            self.pointer.forget(index);
        }

        if let Some(index) = self
            .focus
            .current()
            .filter(|&index| self.widgets[index].invisible())
        {
            self.focus.forget(index);
        }

        let top = if dock_changed {
            self.dock_top - 4
        } else {
            old_top.min(tray_top) - if live_moved { 56 } else { 4 }
        };
        let top = top.max(0);

        Some(Rect::new(0, top, RAIL_WIDTH, clock.bottom() + 4 - top))
    }
}

fn rows(count: usize, columns: usize) -> i32 {
    count.div_ceil(columns) as i32
}

fn cell(top: i32, index: usize, count: usize, columns: usize) -> Rect {
    let row = index / columns;
    let used = (count - row * columns).min(columns) as i32;
    let row_width = (used - 1) * PITCH + CELL;
    let x = (RAIL_WIDTH - row_width) / 2 + (index % columns) as i32 * PITCH;
    let y = top + row as i32 * PITCH;

    Rect::new(x, y, CELL, CELL)
}

fn set_cell(widget: &mut Widget, rect: Rect) -> bool {
    let changed = widget.rect != rect;
    widget.rect = rect;

    changed
}
