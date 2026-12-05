use super::*;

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
                1 => self.picker = None,
                28 => self.pending = Some(Command::Save(picker.path().to_owned())),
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

        match event.key {
            1 => self.closed = true,
            15 => self.tab(id, event.mods.shift()),
            28 | 57 if self.focus.is_some() => {
                if let Some(action) = self.toolbar(id).and_then(|toolbar| toolbar.at(self.focus?)) {
                    self.action(action);
                }
            }
            28 => {
                if self
                    .selection
                    .as_ref()
                    .is_some_and(|selection| selection.confirmed)
                {
                    self.action(Action::Save);
                } else if let Some((_, point)) = self.pointer {
                    self.confirm(id, point);
                }
            }
            103 => self.nudge(0, -1, event.mods.shift()),
            105 => self.nudge(-1, 0, event.mods.shift()),
            106 => self.nudge(1, 0, event.mods.shift()),
            108 => self.nudge(0, 1, event.mods.shift()),
            _ => {}
        }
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
            Action::Mode(mode) => {
                self.mode = mode;
                self.selection = None;
                self.tool = Tool::Select;
                self.focus = None;
            }
            Action::Tool(tool) => {
                self.tool = tool;

                if let Some(selection) = &mut self.selection {
                    selection.marks.clear_selection();
                }
            }
            Action::Color if !effect => {
                let index = COLORS
                    .iter()
                    .position(|color| *color == self.color)
                    .unwrap_or(0);
                self.color = COLORS[(index + 1) % COLORS.len()];
                self.restyle(effect);
            }
            Action::Color => {}
            Action::Width => {
                self.width = self.width % 12 + 1;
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
                    Action::SaveAs => self.choose_folder(self.folder.clone()),
                    _ => unreachable!(),
                }
            }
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
            1 => {
                selection.marks.cancel();
                self.typing = None;
            }
            28 => {
                selection.marks.finish(edit.value().to_owned());
                self.typing = None;
            }
            14 => edit.backspace(),
            102 => edit.home(),
            105 => edit.left(),
            106 => edit.right(),
            107 => edit.end(),
            _ if key.mods.ctrl() => {
                if key.sym == 0x61 || key.sym == 0x41 {
                    edit.select_all();
                }
            }
            _ => {
                if let Some(character) = key.text.filter(|c| !c.is_control()) {
                    edit.insert(character);
                }
            }
        }
    }
}
