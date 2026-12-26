//! Scrolling and keyboard reveal for detail cards with variable-height rows.
use super::rows::{list_len, row_height};
use super::{Card, ENTRY, trust};
use crate::dashboard::details::Options;

impl Card {
    /// First row after one wheel step down (`down`) or up from the shown window.
    pub fn scrolled(&self, options: &Options, down: bool) -> usize {
        if down {
            (self.first + 1..list_len(options))
                .find(|&index| !trust(&options.rows[index]))
                .unwrap_or(self.first)
        } else {
            (0..self.first)
                .rev()
                .find(|&index| !trust(&options.rows[index]))
                .unwrap_or(0)
        }
    }
}

/// First and end index of the rows that fit the list: from the wheel position, else
/// keeping the selection visible.
pub(super) fn window(options: &Options, limit: i32) -> (usize, usize) {
    let rows = &options.rows[..list_len(options)];
    let extra = |index: usize| {
        if options.reply.is_some() && index == options.selected {
            ENTRY
        } else {
            0
        }
    };

    let height = |index| row_height(options, index) + extra(index);
    let last = rows.len().saturating_sub(1);
    let scroll = options.scroll.filter(|_| options.reply.is_none());
    let target = scroll.unwrap_or(options.selected).min(last);
    // Fit backward from the selected row, or clamp the wheel to the last
    // window. Only the rows within a viewport need measuring.
    let mut first = if scroll.is_some() {
        rows.len()
    } else {
        (target + 1).min(rows.len())
    };
    let mut remaining = limit;
    while first > 0 {
        remaining -= height(first - 1);
        if remaining < 0 {
            break;
        }
        first -= 1;
    }
    first = first.min(target);

    if first > 0 && rows.get(first).is_some_and(trust) {
        first -= 1;
    }

    let mut end = first;
    let mut used = 0;
    while end < rows.len() && used + height(end) <= limit {
        used += height(end);
        end += 1;
    }

    (first, end)
}
