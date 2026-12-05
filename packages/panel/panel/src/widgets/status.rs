//! Geometry of the rail status group: one neutral card of 28 px icon cells, a divider
//! between the network and level groups, and the dashboard chevron as its last row.

use crate::providers::Indicator;
use stilra_raster::IconKind;
use stilra_ui::Rect;

/// Card position and size: the rail's inner width.
const CARD_X: i32 = 8;
const CARD_WIDTH: i32 = 56;
const PADDING: i32 = 6;

/// Icon cell: 28 px square, centered in the card, 2 px between cells.
const CELL: i32 = 28;
const CELL_X: i32 = CARD_X + (CARD_WIDTH - CELL) / 2;
const CELL_GAP: i32 = 2;

/// Chevron row: nearly the card width, 24 px high.
const CHEVRON_X: i32 = CARD_X + 4;
const CHEVRON_WIDTH: i32 = CARD_WIDTH - 8;
const CHEVRON_HEIGHT: i32 = 24;

/// Clock below the card: stacked HH and MM, no card.
pub const CLOCK_HEIGHT: i32 = 48;
pub const CLOCK_BOTTOM: i32 = 12;
const CLOCK_GAP: i32 = 8;

/// Where every status slot and the card sit for the visible indicators.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Cell rectangle per slot; an empty rectangle for a hidden slot.
    pub cells: [Rect; 10],
    pub card: Rect,
    /// Separator above the chevron row, and between the network and level groups.
    /// An empty rectangle when not shown.
    pub lines: [Rect; 2],
}

/// Wi-Fi, Ethernet, VPN and Bluetooth form the network group.
pub fn is_network(icon: IconKind) -> bool {
    matches!(
        icon,
        IconKind::Wifi(_)
            | IconKind::WifiOff
            | IconKind::Ethernet
            | IconKind::EthernetOff
            | IconKind::Vpn
            | IconKind::Bluetooth
    )
}

/// Packs the visible slots upward from the clock. The last slot is the chevron row.
pub fn place(clock_top: i32, slots: &[Option<Indicator>; 10]) -> Placement {
    let card_bottom = clock_top - CLOCK_GAP;
    let mut cursor = card_bottom - PADDING;
    let mut cells = [Rect::default(); 10];
    let mut lines = [Rect::default(); 2];
    let last = slots.len() - 1;

    if slots[last].is_some() {
        cursor -= CHEVRON_HEIGHT;
        cells[last] = Rect::new(CHEVRON_X, cursor, CHEVRON_WIDTH, CHEVRON_HEIGHT);
    }

    let has_cells = slots[..last].iter().any(Option::is_some);

    if has_cells {
        cursor -= 4;
        lines[0] = Rect::new(CARD_X + 8, cursor, CARD_WIDTH - 16, 1);
        cursor -= 3;
    }

    let mut below_is_level = false;

    for slot in (0..last).rev() {
        let Some(indicator) = slots[slot] else {
            continue;
        };

        let network = is_network(indicator.icon);

        if network && below_is_level {
            cursor -= 2;
            lines[1] = Rect::new(CARD_X + 16, cursor, CARD_WIDTH - 32, 1);
            cursor -= 3;
        }

        below_is_level = !network;
        cursor -= CELL;
        cells[slot] = Rect::new(CELL_X, cursor, CELL, CELL);
        cursor -= CELL_GAP;
    }

    let top = if has_cells {
        cursor + CELL_GAP - PADDING
    } else {
        cursor - PADDING
    };

    Placement {
        cells,
        card: Rect::new(CARD_X, top, CARD_WIDTH, card_bottom - top),
        lines,
    }
}
