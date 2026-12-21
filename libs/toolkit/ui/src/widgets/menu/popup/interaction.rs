//! Pointer hover and keyboard focus of a popup menu.

use super::{SECTION, height_of, item::Kind};
use crate::Rect;
use crate::widgets::menu::{Driver, Menu, MenuAction, PopupItem, ROW_HEIGHT};
use stilra_input::keys::{KEY_END, KEY_ENTER, KEY_HOME, KEY_KEYPAD_ENTER, KEY_RIGHT, KEY_SPACE};

impl Menu {
    pub fn hover_popup<'a>(
        &mut self,
        area: Rect,
        position: Option<(i32, i32)>,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) -> bool {
        let inner = area.inset(Self::POPUP_ROW_INSET);
        let inside = position.is_some_and(|(x, y)| inner.contains(x, y));
        let next = position.filter(|_| inside).and_then(|(x, y)| {
            let mut top = inner.y - self.scroll;
            (0..count).find(|&index| {
                let item = items(index);
                let row = Rect::new(
                    inner.x,
                    top + i32::from(item.section) * SECTION,
                    inner.width,
                    ROW_HEIGHT,
                );
                top += height_of(item);
                item.enabled && item.kind != Kind::Separator && row.contains(x, y)
            })
        });

        // Keys continue from the row the pointer last chose.
        if let Some(index) = next {
            self.focus = index;
        }

        // Between rows (a separator, the padding) nothing is highlighted: the keyboard
        // focus row shows only while the pointer is elsewhere or after a key.
        let driver = match (next, self.driver, inside) {
            (Some(_), ..) | (None, Driver::Away | Driver::Inside, true) => Driver::Inside,
            (None, Driver::Keys, _) => Driver::Keys,
            (None, _, false) => Driver::Away,
        };

        let entered = std::mem::replace(&mut self.driver, driver) != driver;
        let moved = std::mem::replace(&mut self.hover, next) != next;
        entered || moved
    }

    /// The keyboard focus row painted as highlighted when no row is hovered.
    pub(super) fn shown_focus<'a>(
        &self,
        count: usize,
        items: &impl Fn(usize) -> PopupItem<'a>,
    ) -> Option<usize> {
        (self.focus..count)
            .chain(0..self.focus.min(count))
            .find(|&index| items(index).enabled && items(index).kind != Kind::Separator)
            .filter(|_| match self.driver {
                Driver::Keys => true,
                Driver::Away => !self.quiet_focus,
                Driver::Inside => false,
            })
    }

    pub fn key_popup<'a>(
        &mut self,
        area: Rect,
        code: u32,
        count: usize,
        items: impl Fn(usize) -> PopupItem<'a>,
    ) -> MenuAction {
        let enabled = |index| {
            let item = items(index);
            item.enabled && item.kind != Kind::Separator
        };

        if self.focus >= count || !enabled(self.focus) {
            self.focus = (0..count).find(|&index| enabled(index)).unwrap_or(0);
        }

        let next = match code {
            KEY_HOME => (0..count).find(|&index| enabled(index)),
            KEY_END => (0..count).rev().find(|&index| enabled(index)),
            KEY_RIGHT if self.focus < count && items(self.focus).is_submenu() => {
                return MenuAction::Activate(self.focus);
            }
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE
                if self.focus < count && !enabled(self.focus) =>
            {
                return MenuAction::Keep;
            }
            _ => {
                let action = self.key_action(code, count, enabled);

                if action != MenuAction::Redraw {
                    return action;
                }

                Some(self.focus)
            }
        };

        if let Some(index) = next.filter(|&index| index < count) {
            self.focus = index;
            let inner = area.inset(Self::POPUP_ROW_INSET);
            self.sync_scroll(
                (crate::widgets::menu::scroll::content_height(count, &items) - inner.height).max(0),
            );
            // Measure against where a running glide is heading, so held keys chain.
            let goal = self.scroll_goal();
            let shift = self.scroll - goal;
            let row = self.popup_row(area, index, &items);
            let target = goal + (row.bottom() + shift - inner.bottom()).max(0)
                - (inner.y - (row.y + shift)).max(0);
            self.scroll_to(target);
        }

        self.hover = None;
        self.driver = Driver::Keys;
        MenuAction::Redraw
    }
}
