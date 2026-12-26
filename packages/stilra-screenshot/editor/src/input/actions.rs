use super::*;

mod crop;
use crate::{
    destination::Intent,
    toolbar::{DELAYS, OptionsMenu, Stage},
};
use stilra_input::keys::{
    KEY_DOWN, KEY_ENTER, KEY_ESC, KEY_KEYPAD_ENTER, KEY_LEFT, KEY_RIGHT, KEY_SPACE, KEY_TAB, KEY_UP,
};

impl Editor {
    pub(super) fn handle_key(&mut self, id: u32, event: KeyEvent) {
        if !self.lifecycle.accepts_input() {
            return;
        }

        if self
            .focus_owner
            .is_some_and(|owner| self.displays.output(owner).is_none())
        {
            self.focus = None;
        }

        let id = key_output(self.focus, self.focus_owner, self.pointer, id);
        self.focus_owner = Some(id);
        self.change();

        if self.typing.is_some() {
            self.edit(event);
            return;
        }

        if self.context.take().is_some() && event.key == KEY_ESC {
            return;
        }

        if event.mods.ctrl() {
            match event.sym {
                0x63 | 0x43 => self.action(Action::Copy),
                0x73 | 0x53 if event.mods.shift() => self.action(Action::SaveAs),
                0x73 | 0x53 => self.action(Action::Save),
                0x7a | 0x5a if event.mods.shift() => self.action(Action::Redo),
                0x7a | 0x5a => self.action(Action::Undo),
                _ => {}
            }

            return;
        }

        if self.controls.options == OptionsMenu::Delay {
            match event.key {
                KEY_ESC => {
                    self.controls.options = OptionsMenu::Settings;
                    self.focus = self
                        .toolbar(id)
                        .and_then(|toolbar| toolbar.index(Action::Delay));
                    return;
                }
                KEY_UP | KEY_DOWN => {
                    self.focus_delay(id, event.key == KEY_DOWN);
                    return;
                }
                KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if self.focus.is_none() => {
                    self.controls.options = OptionsMenu::Settings;
                    return;
                }
                _ => {}
            }
        }

        match event.key {
            KEY_ESC if self.controls.options == OptionsMenu::Settings => {
                self.controls.options = OptionsMenu::Closed;
                self.focus = self
                    .toolbar(id)
                    .and_then(|toolbar| toolbar.index(Action::Options));
            }
            KEY_ESC if self.controls.style => {
                self.controls.style = false;
                self.focus = None;
            }
            KEY_ESC if self.previous_crop.is_some() => {
                self.cancel_crop();
            }
            KEY_ESC => self.lifecycle.close(),
            KEY_TAB => self.tab(id, event.mods.shift()),
            KEY_ENTER | KEY_KEYPAD_ENTER | KEY_SPACE if self.focus.is_some() => {
                if let Some(action) = self.focus.and_then(|index| self.toolbar(id)?.at(index))
                    && self.action_enabled(id, action)
                {
                    self.action(action);
                }
            }
            KEY_ENTER | KEY_KEYPAD_ENTER if self.controls.editing() => self.action(Action::Save),
            KEY_ENTER | KEY_KEYPAD_ENTER => self.start_capture(),
            KEY_UP => self.nudge(0, -1, event.mods.shift()),
            KEY_LEFT => self.nudge(-1, 0, event.mods.shift()),
            KEY_RIGHT => self.nudge(1, 0, event.mods.shift()),
            KEY_DOWN => self.nudge(0, 1, event.mods.shift()),
            _ => {}
        }
    }

    fn focus_delay(&mut self, id: u32, forward: bool) {
        let Some(toolbar) = self.toolbar(id) else {
            return;
        };

        let selected = DELAYS
            .iter()
            .position(|&delay| delay == self.controls.delay)
            .unwrap_or_default();

        let current = match self.focus.and_then(|index| toolbar.at(index)) {
            Some(Action::ChooseDelay(index)) => index,
            _ => selected,
        };

        let next = if forward {
            (current + 1).min(DELAYS.len() - 1)
        } else {
            current.saturating_sub(1)
        };
        self.focus = toolbar.index(Action::ChooseDelay(next));
    }

    fn nudge(&mut self, x: i32, y: i32, resize: bool) {
        if let Some(selection) = &mut self.selection {
            selection.crop.nudge(x, y, resize);
            self.mode = Mode::Region;
            self.focus = None;
        }
    }

    fn tab(&mut self, id: u32, back: bool) {
        let Some(toolbar) = self.toolbar(id) else {
            return;
        };

        let length = toolbar.len();
        let enabled = |&index: &usize| {
            toolbar
                .at(index)
                .is_some_and(|action| self.action_enabled(id, action))
        };

        self.focus = if back {
            (0..self.focus.unwrap_or(length)).rev().find(enabled)
        } else {
            (self.focus.map_or(0, |index| index + 1)..length).find(enabled)
        };
    }

    pub(super) fn action(&mut self, action: Action) {
        if !self.lifecycle.accepts_input() {
            return;
        }

        if matches!(action, Action::Destination | Action::SaveAs) && self.files.is_none() {
            return;
        }

        crop::prepare_switch(
            action,
            self.controls.stage,
            &mut self.selection,
            &mut self.previous_crop,
            &mut self.mode,
        );

        let effect = self
            .selection
            .as_ref()
            .and_then(|selection| selection.marks.selected())
            .map_or(self.tool, |(_, tool)| tool)
            .effect();

        match action {
            Action::Options => {
                self.controls.options = match self.controls.options {
                    OptionsMenu::Closed => OptionsMenu::Settings,
                    OptionsMenu::Settings | OptionsMenu::Delay => OptionsMenu::Closed,
                };
                self.controls.style = false;
            }
            Action::Delay => self.controls.options = OptionsMenu::Delay,
            Action::ChooseDelay(index) => {
                self.controls.delay = DELAYS[index];
                self.controls.options = OptionsMenu::Settings;

                if self.focus.is_some() {
                    self.focus = self
                        .focus_owner
                        .and_then(|id| self.toolbar(id))
                        .and_then(|toolbar| toolbar.index(Action::Delay));
                }
            }
            Action::Pointer => {
                self.controls.pointer = !self.controls.pointer;
                self.controls.options = OptionsMenu::Settings;
            }
            Action::Destination => {
                self.controls.options = OptionsMenu::Settings;
                self.lifecycle
                    .queue(Command::ChooseDestination(Intent::Remember));
            }
            Action::Crop => {
                if !self.controls.editing() {
                    return;
                }

                self.controls.stage = Stage::Crop;
                self.controls.style = false;
                self.tool = Tool::Select;

                if let Some(selection) = &mut self.selection {
                    selection.marks.clear_selection();
                }
            }
            Action::Mode(mode) => {
                self.mode = mode;
                self.tool = Tool::Select;
                self.controls.style = false;
                self.controls.stage = Stage::Selection;
                self.controls.options = OptionsMenu::Closed;

                if mode == Mode::Output {
                    self.start_capture();
                }

                self.focus = None;
            }
            Action::Tool(tool) => {
                if !self.controls.editing() {
                    return;
                }

                self.controls.style =
                    tool != Tool::Select && (self.tool != tool || !self.controls.style);
                self.controls.stage = Stage::Annotation;
                self.tool = tool;

                if let Some(selection) = &mut self.selection {
                    selection.marks.clear_selection();
                }
            }
            Action::Color(index) => {
                self.color = COLORS[index];
                self.restyle(effect);
            }
            Action::Width(width) => {
                self.width = width;
                self.restyle(effect);
            }
            Action::Undo | Action::Redo => {
                if let Some(selection) = &mut self.selection {
                    if action == Action::Undo {
                        selection.marks.undo();
                    } else {
                        selection.marks.redo();
                    }
                }
            }
            Action::Copy | Action::Save | Action::SaveAs => self.export_action(action),
        }
    }

    fn export_action(&mut self, action: Action) {
        if self
            .selection
            .as_ref()
            .is_none_or(|selection| !selection.confirmed)
        {
            return;
        }

        match action {
            Action::Copy => self.lifecycle.queue(Command::Copy),
            Action::Save => self.lifecycle.queue(Command::Save(self.folder.clone())),
            Action::SaveAs => {
                self.lifecycle
                    .queue(Command::ChooseDestination(Intent::SaveAs));
            }
            _ => unreachable!("not an export"),
        }
    }

    fn restyle(&mut self, effect: bool) {
        if let Some(selection) = &mut self.selection {
            let width = if effect { self.width * 4 } else { self.width };
            selection.marks.restyle(self.color, width);
        }
    }

    pub(super) fn edit(&mut self, key: KeyEvent) {
        let (Some(edit), Some(selection)) = (&mut self.typing, &mut self.selection) else {
            return;
        };

        match key.key {
            KEY_ESC => {
                selection.marks.cancel();
                self.typing = None;
            }
            KEY_ENTER | KEY_KEYPAD_ENTER => {
                selection.marks.finish(edit.value().to_owned());
                self.typing = None;
            }
            _ => {
                stilra_app::text_field::key(edit, key);
            }
        }
    }
}

fn key_output(
    focus: Option<usize>,
    owner: Option<u32>,
    pointer: Option<(u32, Point)>,
    keyboard: u32,
) -> u32 {
    focus
        .and(owner)
        .or_else(|| pointer.map(|p| p.0))
        .unwrap_or(keyboard)
}

#[test]
fn tab_focus_stays_with_its_toolbar_across_pointer_crossings() {
    assert_eq!(key_output(Some(6), Some(1), Some((2, (3, 4))), 3), 1);
    assert_eq!(key_output(None, Some(1), Some((2, (3, 4))), 3), 2);
}
