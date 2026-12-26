//! Power menu state: the item list, the confirm step and what keys and clicks do.

use super::layout::{Layout, Target};
use stilra_app::overlay::Input;
use stilra_input::keys::{
    KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP,
};
use stilra_ui::widgets::{ConfirmDialog, Decision};
use stilra_wlclient::{BUTTON_LEFT, KeyEvent, PointerEvent};

/// One power action in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Lock,
    Logout,
    Suspend,
    Reboot,
    PowerOff,
}

/// List order, top to bottom.
pub const ITEMS: [Item; 5] = [
    Item::Lock,
    Item::Logout,
    Item::Suspend,
    Item::Reboot,
    Item::PowerOff,
];

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Self::Lock => "Lock",
            Self::Logout => "Log out",
            Self::Suspend => "Suspend",
            Self::Reboot => "Restart",
            Self::PowerOff => "Power off",
        }
    }

    /// Whether the item asks again before running.
    pub fn confirms(self) -> bool {
        matches!(self, Self::Logout | Self::Reboot | Self::PowerOff)
    }

    /// Line under the confirm title.
    pub fn warning(self) -> &'static str {
        match self {
            Self::Logout => "Open applications will close.",
            Self::Reboot => "The computer restarts now.",
            _ => "The computer turns off now.",
        }
    }
}

/// What is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    List,
    Confirm(Item),
}

/// How the menu ended, or that it is still open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Closed,
    Run(Item),
}

pub struct Menu {
    pub view: View,
    /// Focused list row.
    pub focus: usize,
    keyboard: bool,
    pub confirm: ConfirmDialog,
    pub outcome: Outcome,
    pub dirty: bool,
}

impl Menu {
    pub fn hit(&self, layout: &Layout, x: f64, y: f64) -> stilra_ui::interact::PointerHit<usize> {
        use stilra_ui::interact::PointerHit;

        match layout.target(self.view, self.confirm, x, y) {
            Target::Row(index) => PointerHit::Action(index),
            Target::Confirm(choice) if self.confirm.choose(choice).is_some() => {
                PointerHit::Action(ITEMS.len() + usize::from(choice == Decision::Accept))
            }
            _ => PointerHit::None,
        }
    }

    pub fn new() -> Self {
        Self {
            view: View::List,
            focus: 0,
            keyboard: false,
            confirm: ConfirmDialog::new().destructive(),
            outcome: Outcome::Open,
            dirty: true,
        }
    }

    pub fn handle(&mut self, input: Input, layout: &Layout) {
        if self.outcome != Outcome::Open {
            return;
        }

        if matches!(
            input,
            Input::Pointer(PointerEvent::Move { .. } | PointerEvent::Enter { .. })
        ) {
            self.dirty |= std::mem::take(&mut self.keyboard);
        }

        match input {
            Input::Key(event) => self.key(event),
            Input::Pointer(event) => self.pointer(event, layout),
        }
    }

    fn key(&mut self, event: KeyEvent) {
        match event.key {
            KEY_ESC if !event.repeated => self.back(),
            KEY_UP => self.move_focus(false),
            KEY_DOWN => self.move_focus(true),
            KEY_LEFT | KEY_RIGHT if matches!(self.view, View::Confirm(_)) => self.move_focus(true),
            KEY_TAB => self.move_focus(!event.mods.shift()),
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if !event.repeated => match self.view {
                View::List => self.activate_row(self.focus),
                View::Confirm(_) => self.decide(self.confirm.activate()),
            },
            _ => {}
        }
    }

    pub fn visible_focus(&self, tints: [f32; ITEMS.len()]) -> Option<usize> {
        (self.keyboard || tints.iter().all(|&tint| tint == 0.)).then_some(self.focus)
    }
    fn move_focus(&mut self, forward: bool) {
        self.keyboard = true;
        if matches!(self.view, View::Confirm(_)) {
            self.confirm.move_focus();
        } else {
            let count = ITEMS.len();
            let step = if forward { 1 } else { count - 1 };
            self.focus = (self.focus + step) % count;
        }

        self.dirty = true;
    }

    /// Escape: confirm view returns to the list; the list closes the menu.
    fn back(&mut self) {
        match self.view {
            View::List => self.outcome = Outcome::Closed,
            View::Confirm(_) => {
                self.view = View::List;
                self.dirty = true;
            }
        }
    }

    fn activate_row(&mut self, index: usize) {
        let item = ITEMS[index];

        if item.confirms() {
            self.view = View::Confirm(item);
            self.focus = index;
            self.confirm.focus_on(Decision::Cancel);
            self.dirty = true;
        } else {
            self.outcome = Outcome::Run(item);
        }
    }

    fn decide(&mut self, decision: Option<Decision>) {
        match (self.view, decision) {
            (View::Confirm(item), Some(Decision::Accept)) => self.outcome = Outcome::Run(item),
            (_, Some(Decision::Cancel)) => self.back(),
            _ => {}
        }
    }

    fn pointer(&mut self, event: PointerEvent, layout: &Layout) {
        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
        {
            match layout.target(self.view, self.confirm, x, y) {
                Target::Row(index) => self.activate_row(index),
                Target::Confirm(choice) => self.decide(self.confirm.choose(choice)),
                Target::Card => {}
                Target::Outside => self.outcome = Outcome::Closed,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(key: u32) -> Input {
        Input::Key(KeyEvent {
            key,
            sym: 0,
            text: None,
            mods: stilra_wlclient::KeyMods::NONE,
            repeated: false,
        })
    }
    #[test]
    fn first_terminal_choice_wins() {
        let layout = Layout::new(800, 600);
        for (first, last, expected) in [
            (KEY_ESC, KEY_ENTER, Outcome::Closed),
            (KEY_ENTER, KEY_ESC, Outcome::Run(Item::Lock)),
        ] {
            let mut menu = Menu::new();
            menu.handle(key(first), &layout);
            menu.handle(key(last), &layout);
            assert_eq!(menu.outcome, expected);
        }
    }
    #[test]
    fn navigation_shows_focus_despite_stationary_hover() {
        let layout = Layout::new(800, 600);
        let mut menu = Menu::new();
        menu.handle(key(KEY_DOWN), &layout);
        assert_eq!(menu.visible_focus([1., 0., 0., 0., 0.]), Some(1));
        menu.handle(Input::Pointer(PointerEvent::Move { x: 4., y: 5. }), &layout);
        assert_eq!(menu.visible_focus([1., 0., 0., 0., 0.]), None);
    }
}
