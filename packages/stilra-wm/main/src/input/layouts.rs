//! Seat layout configuration and group selection; the layouts themselves are
//! `wm_input::layouts`.

use super::State;
use crate::input::keymap::KeymapStateApi as _;
use crate::input::keymap::KeymapStateParent as _;
use crate::{handlers::desktop::panel::keyboard::PanelKeyboardState as _, trace::Event};
use std::io;
use wm_core::keymap::ALT;
pub(crate) use wm_input::layouts::*;

pub(crate) trait LayoutState {
    fn configure_keyboard_layouts(&mut self, prepared: Option<PreparedLayouts>) -> io::Result<()>;

    /// Switches and shows the new layout; refused while locked, where nothing may start.
    fn next_keyboard_layout(&mut self);
}

impl LayoutState for State {
    fn configure_keyboard_layouts(&mut self, prepared: Option<PreparedLayouts>) -> io::Result<()> {
        if self.seat.keyboard_layouts.as_ref().map(Layouts::prepared) == prepared.as_ref() {
            return Ok(());
        }

        let previous_alt_mask = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or(ALT, |layout| layout.alt_masks().0);
        self.seat.keyboard_layouts = match prepared {
            Some(prepared) => Some(Layouts::build(
                prepared,
                self.seat.keyboard_layouts.as_ref(),
            )?),
            None => None,
        };
        self.seat.mods[0] &= !previous_alt_mask;
        self.seat.mods[0] = self.seat.configured_alt(self.seat.mods[0]);
        self.seat.mods[3] = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or(self.seat.source_keyboard_group, Layouts::group);
        self.send_keymap();
        self.send_modifiers();
        self.trace_layout();

        Ok(())
    }

    fn next_keyboard_layout(&mut self) {
        if self.session.lock.locked() {
            return;
        }

        if let Some(index) = self.advance_keyboard_layout() {
            self.session.programs.show_layout(index);
        }
    }
}

pub(super) trait LayoutStateParent {
    fn advance_keyboard_layout(&mut self) -> Option<usize>;
}

impl LayoutStateParent for State {
    fn advance_keyboard_layout(&mut self) -> Option<usize> {
        let layouts = self.seat.keyboard_layouts.as_mut()?;

        if !layouts.switchable() {
            return None;
        }

        let index = layouts.advance();
        self.modifiers(self.seat.mods);
        self.trace_layout();

        Some(index)
    }
}

trait LayoutStateLocal {
    fn trace_layout(&mut self);
}

impl LayoutStateLocal for State {
    fn trace_layout(&mut self) {
        self.broadcast_keyboard_layout();

        if !self.trace.enabled() {
            return;
        }

        let text = Layouts::trace_text(self.seat.keyboard_layouts.as_ref());
        self.trace.push(Event::Text(text.into()));
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
