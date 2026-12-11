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
        let line = Rect::new(22, clock.y - separator_rise(compact), 28, 1);
        let chevron_top = clock.y - 12 - CELL;

        let total_capacity_rows = ((chevron_top - MIN_TRAY_TOP).max(0) / PITCH) as usize;
        let total_capacity = total_capacity_rows * columns;
        let status_rows = rows(status_count, columns);
        let tray_rows_capacity = total_capacity_rows.saturating_sub(status_rows);
        let capacity = tray_rows_capacity * columns;
        let visible_tray = tray_count.min(capacity);

        let old_top = self.tray_top;
        let mut moved = self.compact != compact || self.indicator_line != line;
        self.compact = compact;
        self.indicator_line = line;

        let mut unified_indices = Vec::new();
        let mut visible_tray_count = 0;

        for offset in 0..crate::tray::SLOTS {
            let index = tray_start + offset;
            if !self.widgets[index].kind.invisible() {
                if visible_tray_count < visible_tray {
                    unified_indices.push(index);
                    visible_tray_count += 1;
                } else {
                    moved |= set_cell(&mut self.widgets[index], Rect::default());
                }
            } else {
                moved |= set_cell(&mut self.widgets[index], Rect::default());
            }
        }
        let visible_tray = visible_tray_count;

        for index in status_start..chevron {
            if !self.widgets[index].kind.invisible() {
                unified_indices.push(index);
            } else {
                moved |= set_cell(&mut self.widgets[index], Rect::default());
            }
        }

        let total_count = unified_indices.len();
        let grid_rows = rows(total_count, columns);
        let tray_top = chevron_top - grid_rows * PITCH;
        self.tray_top = tray_top;

        moved |= set_cell(&mut self.widgets[chevron], cell(chevron_top, 0, 1, 1));

        for (grid_index, &widget_index) in unified_indices.iter().enumerate() {
            let rect = grid_cell(tray_top, grid_index, columns);
            moved |= set_cell(&mut self.widgets[widget_index], rect);
        }

        let live_moved = self.reposition_live();
        let dock_changed = self.fit_dock();

        if !moved && !live_moved && !dock_changed {
            return None;
        }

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

fn grid_cell(top: i32, index: usize, columns: usize) -> Rect {
    let row = (index / columns) as i32;
    let col = (index % columns) as i32;
    let start_x = if columns > 1 {
        (RAIL_WIDTH - ((columns - 1) * PITCH + CELL)) / 2
    } else {
        (RAIL_WIDTH - CELL) / 2
    };
    let x = start_x + col * PITCH;
    let y = top + row * PITCH;

    Rect::new(x, y, CELL, CELL)
}

fn set_cell(widget: &mut Widget, rect: Rect) -> bool {
    let changed = widget.rect != rect;
    widget.rect = rect;

    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Desktop;
    use crate::status::Indicator;
    use crate::widgets::{Kind, Plan, Rail};
    use stilra_raster::IconKind;

    struct TestStatus {
        indicators: [Option<Indicator>; 10],
    }

    impl crate::status::Status for TestStatus {
        fn indicators(&self) -> [Option<Indicator>; 10] {
            self.indicators
        }
    }

    fn dummy_indicator() -> Option<Indicator> {
        Some(Indicator {
            icon: IconKind::NetworkWireless,
            available: true,
            badge: None,
            percent: None,
        })
    }

    #[test]
    fn test_layout_combinations() {
        let desktop = Desktop::default();
        let mut indicators = [None; 10];
        for i in 0..5 {
            indicators[i] = dummy_indicator();
        }
        indicators[9] = Some(Indicator {
            icon: IconKind::ChevronRight,
            available: true,
            badge: None,
            percent: None,
        });

        let status = TestStatus { indicators };
        let mut rail = Rail::new(800, Plan::default(), &desktop, &status);
        let tray_start = rail.tray_start();

        // 1) 0 tray + 5 status (total 5 <= 5 -> compact = false)
        rail.layout_indicators();
        assert!(!rail.compact);

        // 2) 1 tray + 5 status (total 6 > 5 -> compact = true)
        rail.widgets[tray_start].kind = Kind::Tray(stilra_tray::ItemId("t1".into()));
        rail.layout_indicators();
        assert!(rail.compact);

        // 3) 2 tray + 4 status (total 6 > 5 -> compact = true)
        rail.widgets[tray_start + 1].kind = Kind::Tray(stilra_tray::ItemId("t2".into()));
        let chevron = rail.widgets.len() - 2;
        let status_start = chevron + 1 - SLOTS;
        rail.widgets[status_start].kind = Kind::Hidden;
        rail.layout_indicators();
        assert!(rail.compact);

        // 4) 3 tray + 5 status
        rail.widgets[tray_start + 2].kind = Kind::Tray(stilra_tray::ItemId("t3".into()));
        rail.widgets[status_start].kind = Kind::Status(indicators[0].unwrap());
        rail.layout_indicators();
        assert!(rail.compact);
    }

    #[test]
    fn test_fit_dock_overflow() {
        let desktop = Desktop::default();
        let status = TestStatus { indicators: [None; 10] };
        let plan = Plan {
            numbers: vec![1, 2, 3],
            apps: vec![
                crate::desktop::AppGroup {
                    key: "a1".into(),
                    ids: vec![],
                    name: "App 1".into(),
                },
                crate::desktop::AppGroup {
                    key: "a2".into(),
                    ids: vec![],
                    name: "App 2".into(),
                },
            ],
        };
        let mut rail = Rail::new(300, plan, &desktop, &status);
        rail.layout_indicators();
        assert!(rail.fit_dock());
    }
}
