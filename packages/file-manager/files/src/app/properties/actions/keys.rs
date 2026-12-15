use stilra_app::{keymap, text_field, wl::KeyEvent};

use super::{Action, State};
use crate::app::properties::filename;

impl State {
    pub(super) fn key(&mut self, event: KeyEvent) -> Option<Action> {
        if event.sym == keymap::ESC {
            if std::mem::take(&mut self.editing_name) {
                self.name = stilra_app::ui::TextEdit::new(filename(&self.paths[0]), 0);
                return None;
            }

            return (self.account_picker.take().is_none() && self.picker.take().is_none())
                .then_some(Action::Close);
        }

        if self.work.editing {
            return None;
        }

        if let Some(picker) = &mut self.account_picker {
            let account = picker.key(event)?;
            let picker = self.account_picker.take()?;
            return Some(Action::Edit(picker.edit(self, account)));
        }

        if self.picker.is_some() {
            match event.sym {
                keymap::UP | keymap::DOWN => {
                    if let Some(picker) = &mut self.picker {
                        picker.list.step(
                            if event.sym == keymap::UP { -1 } else { 1 },
                            stilra_sys::time::monotonic_ns(),
                        );
                    }
                }
                keymap::ENTER => {
                    let edit = self.picker.as_ref()?.enter(self)?;
                    self.picker = None;
                    return Some(Action::Edit(edit));
                }
                _ => {}
            }

            return None;
        }

        match keymap::Binding::event(event).parts().1 {
            keymap::TAB if event.mods.ctrl() => {
                self.copy = Default::default();
                let (labels, order) = self.visible_tabs();
                self.tab = order[(self.tab_position()
                    + if event.mods.shift() {
                        labels.len() - 1
                    } else {
                        1
                    })
                    % labels.len()];
                return self.commit_name();
            }
            keymap::TAB if !self.editing_name && !event.mods.alt() => {
                self.copy.cycle(event.mods.shift())
            }
            key if !self.editing_name
                && self.copy.focus.is_some()
                && !event.repeated
                && !event.mods.alt()
                && (matches!(key, keymap::ENTER | 32)
                    || event.mods.ctrl() && key == b'c' as u32) =>
            {
                return self.copy.focus.map(Action::Copy);
            }
            keymap::F2 if self.can_edit_name() => self.focus_name(),
            keymap::ENTER if self.editing_name => return self.commit_name(),
            key if self.tab == 0
                && event.mods.alt()
                && key == b'c' as u32
                && self
                    .data
                    .as_ref()
                    .is_some_and(|data| data.choices.is_some()) =>
            {
                self.open_picker()
            }

            key if self.tab == 1
                && event.mods.alt()
                && key == b'x' as u32
                && self
                    .data
                    .as_ref()
                    .is_some_and(|data| data.entries.iter().all(|entry| entry.regular)) =>
            {
                self.toggle(0o100)
            }

            keymap::ENTER => return self.apply(),
            _ if self.editing_name => {
                text_field::key(&mut self.name, event);
            }
            _ => {}
        }

        None
    }
}
