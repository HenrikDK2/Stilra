//! Power menu state: the item list, the confirm step and what keys and clicks do.

use super::layout::{Layout, Target};
use crate::app::Input;
use stilra_ui::{
    interact::{Direction, Edge, step_row},
    widgets::{ConfirmDialog, Decision},
};

use stilra_wlclient::{BUTTON_LEFT, KeyEvent, PointerEvent};

// Linux evdev key codes.
const KEY_ESC: u32 = 1;
const KEY_TAB: u32 = 15;
const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_KEYPAD_ENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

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
    pub confirm: ConfirmDialog,
    pub outcome: Outcome,
    pub dirty: bool,
}

impl Menu {
    pub fn new() -> Self {
        Self {
            view: View::List,
            focus: 0,
            confirm: ConfirmDialog::new().destructive(),
            outcome: Outcome::Open,
            dirty: true,
        }
    }

    pub fn handle(&mut self, input: Input, layout: &Layout) {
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

    fn move_focus(&mut self, forward: bool) {
        if matches!(self.view, View::Confirm(_)) {
            self.confirm.move_focus();
        } else if let Some(next) = step_row(
            0..ITEMS.len(),
            Some(self.focus),
            Direction::from_forward(forward),
            Edge::Wrap,
        ) {
            self.focus = next;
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
        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                self.dirty |= match layout.target(self.view, self.confirm, x, y) {
                    Target::Row(index) if self.focus != index => {
                        self.focus = index;
                        true
                    }
                    Target::Confirm(choice) => self.confirm.focus_on(choice),
                    _ => false,
                };
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => match layout.target(self.view, self.confirm, x, y) {
                Target::Row(index) => self.activate_row(index),
                Target::Confirm(choice) => self.decide(self.confirm.choose(choice)),
                Target::Card => {}
                Target::Outside => self.outcome = Outcome::Closed,
            },
            _ => {}
        }
    }
}
