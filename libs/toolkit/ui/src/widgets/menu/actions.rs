use super::{KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_SPACE, KEY_UP, Menu, MenuAction, ROW_HEIGHT};
use crate::{Rect, interact::State};

const KEY_TAB: u32 = 15;

pub(super) struct ActionRows {
    height: i32,
    padding: i32,
}

impl Default for ActionRows {
    fn default() -> Self {
        Self {
            height: ROW_HEIGHT,
            padding: 0,
        }
    }
}

impl Menu {
    /// Set up a menu with custom row painting and the first enabled action focused.
    ///
    /// ```text
    /// use stilra_ui::widgets::{Menu, MenuAction};
    /// let mut menu = Menu::actions(3, |index| index != 0).row_height(28).padding(6);
    /// assert_eq!(menu.key_action(28, 3, |index| index != 0), MenuAction::Activate(1));
    /// ```
    pub fn actions(count: usize, enabled: impl Fn(usize) -> bool) -> Self {
        Self {
            focus: (0..count).find(|&index| enabled(index)).unwrap_or(0),
            ..Self::default()
        }
    }

    /// Set the height of custom action rows, in logical pixels.
    pub fn row_height(mut self, height: i32) -> Self {
        self.action_rows.height = height.max(1);
        self
    }

    /// Set the inset around custom action rows, in logical pixels.
    pub fn padding(mut self, padding: i32) -> Self {
        self.action_rows.padding = padding.max(0);
        self
    }

    pub fn actions_height(&self, count: usize) -> i32 {
        i32::try_from(count)
            .unwrap_or(i32::MAX)
            .saturating_mul(self.action_rows.height)
            .saturating_add(self.action_rows.padding.saturating_mul(2))
    }

    /// Move between enabled actions. Escape and Tab close the menu.
    pub fn key_action(
        &mut self,
        code: u32,
        count: usize,
        enabled: impl Fn(usize) -> bool,
    ) -> MenuAction {
        let next = match code {
            KEY_UP => (0..self.focus.min(count))
                .rev()
                .find(|&index| enabled(index)),
            KEY_DOWN => (self.focus.saturating_add(1)..count).find(|&index| enabled(index)),
            KEY_ENTER | KEY_SPACE if self.focus < count && enabled(self.focus) => {
                return MenuAction::Activate(self.focus);
            }
            KEY_ESCAPE | KEY_TAB => return MenuAction::Close,
            _ => return MenuAction::Keep,
        };

        if let Some(index) = next {
            self.focus = index;
        }

        self.hover = None;
        MenuAction::Redraw
    }

    /// Update pointer hover. Returns true when the menu needs repainting.
    pub fn hover_action(
        &mut self,
        area: Rect,
        count: usize,
        position: Option<(i32, i32)>,
        enabled: impl Fn(usize) -> bool,
    ) -> bool {
        let hover = position
            .and_then(|(x, y)| {
                (0..count).find(|&index| self.action_rect(area, index).contains(x, y))
            })
            .filter(|&index| enabled(index));

        std::mem::replace(&mut self.hover, hover) != hover
    }

    pub fn hovered_action(&self) -> Option<usize> {
        self.hover
    }

    /// Paint custom action rows, with keyboard focus hidden during pointer hover.
    pub fn paint_actions(
        &self,
        area: Rect,
        count: usize,
        mut paint: impl FnMut(usize, Rect, State),
    ) {
        for index in 0..count {
            let state = State {
                hover: self.hover == Some(index),
                focus: self.hover.is_none() && self.focus == index,
                ..State::default()
            };

            paint(index, self.action_rect(area, index), state);
        }
    }

    fn action_rect(&self, area: Rect, index: usize) -> Rect {
        let padding = self.action_rows.padding;
        let height = self.action_rows.height;

        Rect::new(
            area.x + padding,
            area.y + padding + index as i32 * height,
            area.width - 2 * padding,
            height,
        )
    }
}
