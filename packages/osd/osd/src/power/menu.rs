//! Power menu state: the item list, the confirm step and what keys and clicks do.

use super::layout::{Layout, Target};
use crate::app::Input;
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

/// Confirm buttons, left to right.
pub const CANCEL: usize = 0;
pub const CONFIRM: usize = 1;

/// How the menu ended, or that it is still open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Open,
    Closed,
    Run(Item),
}

pub struct Menu {
    pub view: View,
    /// Focused list row, or confirm button in the confirm view.
    pub focus: usize,
    pub outcome: Outcome,
    pub dirty: bool,
}

impl Menu {
    pub fn new() -> Self {
        Self {
            view: View::List,
            focus: 0,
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
        let count = match self.view {
            View::List => ITEMS.len(),
            View::Confirm(_) => 2,
        };

        match event.key {
            KEY_ESC if !event.repeated => self.back(),
            KEY_UP => self.move_focus(count, false),
            KEY_DOWN => self.move_focus(count, true),
            KEY_LEFT if matches!(self.view, View::Confirm(_)) => self.move_focus(count, false),
            KEY_RIGHT if matches!(self.view, View::Confirm(_)) => self.move_focus(count, true),
            KEY_TAB => self.move_focus(count, !event.mods.shift()),
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if !event.repeated => {
                self.activate(self.focus)
            }
            _ => {}
        }
    }

    fn move_focus(&mut self, count: usize, forward: bool) {
        self.focus = if forward {
            (self.focus + 1) % count
        } else {
            (self.focus + count - 1) % count
        };
        self.dirty = true;
    }

    /// Escape: confirm view returns to the list; the list closes the menu.
    fn back(&mut self) {
        match self.view {
            View::List => self.outcome = Outcome::Closed,
            View::Confirm(item) => {
                self.view = View::List;
                self.focus = ITEMS
                    .iter()
                    .position(|&candidate| candidate == item)
                    .unwrap_or(0);
                self.dirty = true;
            }
        }
    }

    /// Runs the list row or confirm button `index`.
    fn activate(&mut self, index: usize) {
        match self.view {
            View::List => {
                let item = ITEMS[index];

                if item.confirms() {
                    self.view = View::Confirm(item);
                    self.focus = CANCEL;
                    self.dirty = true;
                } else {
                    self.outcome = Outcome::Run(item);
                }
            }
            View::Confirm(item) if index == CONFIRM => self.outcome = Outcome::Run(item),
            View::Confirm(_) => self.back(),
        }
    }

    fn pointer(&mut self, event: PointerEvent, layout: &Layout) {
        match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                if let Target::Control(index) = layout.target(self.view, x, y)
                    && self.focus != index
                {
                    self.focus = index;
                    self.dirty = true;
                }
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => match layout.target(self.view, x, y) {
                Target::Control(index) => self.activate(index),
                Target::Card => {}
                Target::Outside => self.outcome = Outcome::Closed,
            },
            _ => {}
        }
    }
}
