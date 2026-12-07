//! List geometry and the visible window of a detail card.

use super::{Card, ENTRY, ROW, trust};
use crate::details::{Kind, Options};
use crate::popup::Control;
use stilra_ui::Rect;

const SECTION: i32 = 20;
const LEVEL: i32 = 40;
const INPUT_SECTION: i32 = 24;
/// Tallest list part; longer lists scroll with the selection.
const LIST_MAX: i32 = 6 * ROW;
/// Room for both headings, four outputs and the first input.
const DEVICES_LIST_MAX: i32 = SECTION + INPUT_SECTION + 5 * ROW;

pub(super) fn row_height(options: &Options, index: usize) -> i32 {
    let row = &options.rows[index];

    if options.control == Some(Control::Volume) {
        return match row.kind {
            Kind::Section if index == 0 => SECTION,
            Kind::Section => INPUT_SECTION,
            _ if options.applications() => LEVEL,
            _ => ROW,
        };
    }

    if trust(row) {
        return 0;
    }

    if options.control == Some(Control::Ethernet) {
        return 30;
    }

    match row.kind {
        Kind::Item | Kind::Text => ROW,
        Kind::Section => SECTION,
        Kind::Level(..) => LEVEL,
    }
}

impl Card {
    /// Visible rows and their rectangles, top to bottom.
    pub fn rows<'a>(&self, options: &'a Options) -> impl Iterator<Item = (usize, Rect)> + 'a {
        let card = *self;
        let mut y = self.rect.y + self.heading_height();

        (card.first..card.end).map(move |index| {
            let height = row_height(options, index);
            let mut rect = card.inset(y, height);

            if card.control == Some(Control::Volume) {
                if card.standalone {
                    rect.x += 12;
                    rect.width -= 24;
                }

                if !matches!(options.rows[index].kind, Kind::Section) {
                    rect.height = 32;
                }
            } else if trust(&options.rows[index]) {
                rect = Rect::new(rect.right() - 70, y - ROW, 62, ROW - 4);
            } else {
                rect.x += 6;
                rect.width -= 12;

                if card.control != Some(Control::Wifi) {
                    rect.height = (rect.height - 4).max(0);
                }
            }

            y += height;

            if card.entry && index == options.selected {
                y += ENTRY;
            }

            (index, rect)
        })
    }
}

/// First and end index of the rows that fit the list, keeping the selection visible.
pub(super) fn window(options: &Options, entry: bool) -> (usize, usize) {
    let rows = &options.rows;

    let limit = if options.control == Some(Control::Volume) && !options.applications() {
        DEVICES_LIST_MAX
    } else {
        LIST_MAX
    };
    let extra = |index: usize| {
        if entry && index == options.selected {
            ENTRY
        } else {
            0
        }
    };

    let span = |from: usize, to: usize| -> i32 {
        (from..to)
            .map(|index| row_height(options, index) + extra(index))
            .sum()
    };

    let selected = options.selected.min(rows.len().saturating_sub(1));
    let mut first = 0;

    while first < selected && span(first, selected + 1) > limit {
        first += 1;
    }

    if first > 0 && rows.get(first).is_some_and(trust) {
        first -= 1;
    }

    let mut end = first;

    while end < rows.len() && span(first, end + 1) <= limit {
        end += 1;
    }

    (first, end.max((first + 1).min(rows.len())))
}
