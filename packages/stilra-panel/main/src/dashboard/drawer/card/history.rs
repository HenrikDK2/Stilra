//! Notification history uses the panel surface's frame callbacks and shared scroll physics.
use super::{Card, ENTRY, rows};
use crate::{
    Screen,
    dashboard::details::{
        CardFocus, Kind, Options,
        notices::{ACTIONS, HEAD},
    },
    dashboard::popup::{Control, Detail},
};
use stilra_app::ScrollDriver;
use stilra_wlclient::PointerEvent;

#[derive(Default)]
pub struct History {
    /// Row starts followed by the content bottom. Rebuilt only on content changes.
    tops: Vec<i32>,
    offset: i32,
    driver: ScrollDriver,
    animate: bool,
    viewport: i32,
    reveal: bool,
    changed: bool,
    pub pointer: Option<(f64, f64)>,
    pub presence: super::Presence,
}

impl Options {
    fn selected_slot(&self) -> Option<(i32, i32)> {
        if self.focus != CardFocus::Row && self.reply.is_none() {
            return None;
        }
        let bottom = *self.history.tops.get(self.selected + 1)?;
        // Close shares the heading, secondary actions share the first action.
        let height = match self.rows[self.selected].kind {
            Kind::Close => HEAD,
            Kind::Button { .. } => ACTIONS,
            _ => return None,
        };
        let entry = if self.reply.is_some() { ENTRY } else { 0 };
        Some((bottom - height - entry, bottom))
    }

    pub fn index_history(&mut self) {
        if self.control != Some(Control::Notifications) {
            return;
        }
        let mut tops = super::row_tops(self);
        let bottom = tops
            .last()
            .map_or(0, |y| y + rows::row_height(self, tops.len() - 1));
        tops.push(bottom);
        if self.reply.is_some() {
            for y in tops.iter_mut().skip(self.selected + 1) {
                *y += ENTRY;
            }
        }
        self.history.presence.index(&self.rows);
        self.history.tops = tops;
        self.history.changed = true;
        self.history.reveal = self.focus == CardFocus::Row || self.reply.is_some();
    }
}

impl History {
    pub(super) fn total(&self) -> i32 {
        self.tops.last().copied().unwrap_or_default()
    }

    fn max(&self, height: i32) -> i32 {
        (self.total() - height).max(0)
    }

    pub(super) fn overflow(&self, height: i32) -> Option<(i32, i32)> {
        let max = self.max(height);
        let above = self.offset.min(max);
        (max > 0).then_some((above, max - above))
    }

    pub(super) fn window(&self, height: i32) -> (usize, usize, i32) {
        if height <= 0 || self.total() == 0 {
            return (0, 0, 0);
        }
        let offset = self.offset.min(self.max(height));
        let first = self.tops.partition_point(|&top| top <= offset) - 1;
        let mut end =
            self.tops[..self.tops.len() - 1].partition_point(|&top| top < offset + height);
        // Zero-height controls share the slot immediately above their recorded top.
        while end + 1 < self.tops.len() && self.tops[end + 1] == self.tops[end] {
            end += 1;
        }
        (first, end, self.tops[first] - offset)
    }

    pub fn stop(&mut self) {
        self.driver = ScrollDriver::default();
        self.reveal = false;
    }

    pub fn input(&mut self, card: Card, event: PointerEvent) {
        self.reveal = false;
        let max = self.max(card.list_viewport().height);
        self.driver
            .input(&mut self.offset, max, self.animate, event);
    }

    fn advance(&mut self, height: i32, selected: Option<(i32, i32)>, now: u64) -> bool {
        let max = self.max(height);
        let resized = self.viewport != height;
        self.viewport = height;
        if (std::mem::take(&mut self.reveal) || resized)
            && let Some((top, bottom)) = selected
        {
            self.driver
                .reveal(&mut self.offset, max, self.animate, now, |goal| {
                    goal.min(top).max(bottom - height)
                });
        }
        self.driver.tick(&mut self.offset, max, self.animate, now).1
    }
}

impl Screen {
    pub fn reveal_history(&mut self) {
        if self.options.control == Some(Control::Notifications) {
            self.options.history.reveal = true;
        }
    }

    pub fn sync_history(&mut self, now: u64, animate: bool) -> bool {
        if self.options.control != Some(Control::Notifications) {
            return false;
        }
        if self.section_closing || self.detail != Some(Detail::Status(Control::Notifications)) {
            self.options.history.stop();
            return false;
        }
        let Some(card) = self.drawer_card() else {
            return false;
        };
        let height = card.list_viewport().height;
        if height <= 0 {
            return false;
        }
        let selected = self.options.selected_slot();
        let history = &mut self.options.history;
        history.animate = animate;
        let before = history.offset;
        let moving = history.advance(height, selected, now);
        let gliding = history
            .presence
            .step(now, animate, crate::dashboard::drawer::CONTENT_WIDTH);
        let gone = history.presence.finished(now, animate);
        let settled = gone.is_some();
        if let Some(ids) = gone {
            self.options
                .settle_departures(&ids, stilra_sys::time::instant());
        }
        let history = &mut self.options.history;
        if std::mem::take(&mut history.changed) || before != history.offset || gliding || settled {
            let pointer = history.pointer;
            self.track_card(pointer);
            self.damage_detail();
        }
        moving || gliding || settled
    }
}

#[cfg(test)]
mod tests;
