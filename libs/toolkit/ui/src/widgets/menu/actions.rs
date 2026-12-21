use super::{Menu, MenuAction, ROW_HEIGHT};
use stilra_input::keys::{
    KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_SPACE, KEY_TAB, KEY_UP,
};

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
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE
                if self.focus < count && enabled(self.focus) =>
            {
                return MenuAction::Activate(self.focus);
            }
            KEY_ESC | KEY_TAB => return MenuAction::Close,
            _ => return MenuAction::Keep,
        };

        if let Some(index) = next {
            self.focus = index;
        }

        self.hover = None;
        MenuAction::Redraw
    }

    pub fn hovered_action(&self) -> Option<usize> {
        self.hover
    }
}
