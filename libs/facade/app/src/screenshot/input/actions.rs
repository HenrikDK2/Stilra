use super::*;
use crate::screenshot::toolbar::{DELAYS, OptionsMenu, Stage};

impl Editor {
    pub(super) fn handle_key(&mut self, id: u32, event: KeyEvent) {
        let id = self.pointer.map_or(id, |(output, _)| output);
        self.change();

        if self.typing.is_some() {
            self.edit(event);
            return;
        }

        if let Some(picker) = &mut self.picker {
            match event.key {
                1 => {
                    self.picker = None;
                    self.choosing_destination = false;
                }
                28 => {
                    let path = picker.path().to_owned();
                    self.confirm_folder(path);
                }
                14 => {
                    if let Some(parent) = picker.path().parent().map(std::path::Path::to_owned) {
                        self.choose_folder(parent);
                    }
                }
                103 => picker.scroll(-1),
                108 => picker.scroll(1),
                _ => {}
            }

            return;
        }

        if self.context.take().is_some() && event.key == 1 {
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
                1 => {
                    self.controls.options = OptionsMenu::Settings;
                    self.focus = self
                        .toolbar(id)
                        .and_then(|toolbar| toolbar.index(Action::Delay));
                    return;
                }
                103 | 108 => {
                    self.focus_delay(id, event.key == 108);
                    return;
                }
                28 | 57 if self.focus.is_none() => {
                    self.controls.options = OptionsMenu::Settings;
                    return;
                }
                _ => {}
            }
        }

        match event.key {
            1 if self.controls.options != OptionsMenu::Closed => {
                self.controls.options = OptionsMenu::Closed;
                self.focus = self
                    .toolbar(id)
                    .and_then(|toolbar| toolbar.index(Action::Options));
            }
            1 if self.controls.style => self.controls.style = false,
            1 => self.closed = true,
            15 => self.tab(id, event.mods.shift()),
            28 | 57 if self.focus.is_some() => {
                if let Some(action) = self.focus.and_then(|index| self.toolbar(id)?.at(index)) {
                    self.action(action);
                }
            }
            28 if self.controls.editing() => self.action(Action::Save),
            28 => self.start_capture(),
            103 => self.nudge(0, -1, event.mods.shift()),
            105 => self.nudge(-1, 0, event.mods.shift()),
            106 => self.nudge(1, 0, event.mods.shift()),
            108 => self.nudge(0, 1, event.mods.shift()),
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
        self.focus = match (self.focus, back) {
            (None, false) => Some(0),
            (None, true) => length.checked_sub(1),
            (Some(index), true) => index.checked_sub(1),
            (Some(index), false) => (index + 1 < length).then_some(index + 1),
        };
    }

    pub(super) fn action(&mut self, action: Action) {
        let effect = self
            .selection
            .as_ref()
            .and_then(|selection| selection.marks.selected())
            .map_or(self.tool, |(_, tool)| tool)
            .effect();
        match action {
            Action::Capture => self.start_capture(),
            Action::Options => self.toggle_options(OptionsMenu::Closed, OptionsMenu::Settings),
            Action::Delay => self.toggle_options(OptionsMenu::Settings, OptionsMenu::Delay),
            Action::ChooseDelay(index) => {
                self.controls.delay = DELAYS[index];
                self.controls.options = OptionsMenu::Settings;

                if self.focus.is_some() {
                    self.focus = self
                        .pointer
                        .and_then(|(id, _)| self.toolbar(id))
                        .and_then(|toolbar| toolbar.index(Action::Delay));
                }
            }
            Action::Pointer => {
                self.controls.pointer = !self.controls.pointer;
                self.controls.options = OptionsMenu::Settings;
            }
            Action::Destination => {
                self.controls.options = OptionsMenu::Settings;
                self.choosing_destination = true;
                self.choose_folder(self.folder.clone());
            }
            Action::Crop => {
                self.controls.stage = Stage::Crop;
                self.controls.style = false;
                self.tool = Tool::Select;

                if let Some(selection) = &mut self.selection {
                    selection.marks.clear_selection();
                }
            }
            Action::Mode(mode) => {
                self.mode = mode;
                self.selection = None;
                self.tool = Tool::Select;
                self.focus = None;
                self.controls.stage = Stage::Selection;
                self.controls.options = OptionsMenu::Closed;
            }
            Action::Tool(tool) => {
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
            Action::Copy | Action::Save | Action::SaveAs => {
                if self
                    .selection
                    .as_ref()
                    .is_none_or(|selection| !selection.confirmed)
                {
                    return;
                }

                match action {
                    Action::Copy => self.pending = Some(Command::Copy),
                    Action::Save => self.pending = Some(Command::Save(self.folder.clone())),
                    Action::SaveAs => {
                        self.choosing_destination = false;
                        self.choose_folder(self.folder.clone());
                    }
                    _ => unreachable!(),
                }
            }
        }
    }

    fn toggle_options(&mut self, closed: OptionsMenu, open: OptionsMenu) {
        self.controls.options = if self.controls.options == closed {
            open
        } else {
            closed
        };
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
            1 => {
                selection.marks.cancel();
                self.typing = None;
            }
            28 => {
                selection.marks.finish(edit.value().to_owned());
                self.typing = None;
            }
            _ => {
                crate::text_field::key(edit, key);
            }
        }
    }
}
