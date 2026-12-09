//! Placement of the adaptive tray and status groups.

use super::{Rail, Widget};
use crate::paint::RAIL_WIDTH;
use stilra_ui::Rect;

pub const GLYPH: i32 = 20;
const CELL: i32 = 24;
const PITCH: i32 = CELL + 4;
const MIN_TRAY_TOP: i32 = 100;
const COMPACT_THRESHOLD: usize = 5;

pub const CLOCK_HEIGHT: i32 = 48;
pub const CLOCK_BOTTOM: i32 = 12;

/// Rows the indicator separator sits above the clock slot.
pub const fn separator_rise(compact: bool) -> i32 {
    if compact { 2 } else { 7 }
}

/// Logical gap between the hour and minute digits of the stacked clock.
pub const CLOCK_GAP: i32 = 6;

/// Top rows of `lines` (1 or 2) digit lines of `ink` rows, `gap` rows apart, centred in a
/// `slot`-row cell; the padding above and below differs by at most one row.
pub fn clock_ink_tops(slot: i32, ink: i32, gap: i32, lines: i32) -> [i32; 2] {
    let top = (slot - (ink * lines + gap * (lines - 1))) / 2;

    [top, top + ink + gap]
}

/// Ten icon slots (including the chevron), the keyboard layout label and the muted microphone.
pub const SLOTS: usize = 12;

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
        // Center the separator between the visible chevron and the first clock line.
        let line = Rect::new(22, clock.y - separator_rise(compact), 28, 1);
        let chevron_top = clock.y - 12 - CELL;
        let status_top = chevron_top - rows(status_count, columns) * PITCH;
        let capacity = ((status_top - MIN_TRAY_TOP).max(0) / PITCH) as usize * columns;
        let visible_tray = tray_count.min(capacity);

        let tray_top = status_top - rows(visible_tray, columns) * PITCH;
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
            self.forget_pointer(index);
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
