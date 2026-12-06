use std::{path::PathBuf, sync::atomic::Ordering};

use files_ops::{
    lanes::PropertyTask,
    properties::{Checksum, Edit},
};

use stilra_app::{
    keymap, text_field,
    ui::widgets::{DialogFrame, Tabs},
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

use super::{
    App, State, TABS, filename,
    pages::{Page, footer_button, permissions::permission_bit},
    picker::Kind,
};

use crate::app::navigation::Direction;

enum Action {
    Close,
    Containing(PathBuf),
    Edit(Edit),
}

impl App {
    pub(in super::super) fn properties_pointer(&mut self, id: u64, event: PointerEvent) {
        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        let frame = DialogFrame::new(dialog.bounds());

        if dialog.state.can_edit_name()
            && text_field::pointer(&mut dialog.state.name, &mut self.text, event)
        {
            dialog.state.editing_name = true;
            dialog.invalidate();
            return;
        }

        let action = match event {
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => dialog.state.click(frame, x as i32, y as i32),
            PointerEvent::Scroll { vertical } => {
                let state = &mut dialog.state;

                if let Some(picker) = &mut state.picker {
                    picker.list.step(if vertical > 0. { 3 } else { -3 });
                }

                None
            }
            _ => return,
        };

        dialog.invalidate();
        self.property_action(id, action);
    }

    pub(in super::super) fn properties_key(&mut self, id: u64, event: KeyEvent) {
        if self.text_clipboard_key(event) {
            return;
        }

        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        let action = dialog.state.key(event);
        dialog.invalidate();
        self.property_action(id, action);
    }

    fn property_action(&mut self, id: u64, action: Option<Action>) {
        match action {
            Some(Action::Close) => self.close_properties(id),
            Some(Action::Containing(path)) => {
                self.close_properties(id);
                self.navigate(path, Direction::Visit);
            }
            Some(Action::Edit(edit)) => {
                let Some(dialog) = self.properties.as_mut() else {
                    return;
                };

                let state = &mut dialog.state;
                state.error = None;
                state.stop.store(true, Ordering::Relaxed);
                state.work.editing = self.lanes.property(state.token, PropertyTask::Edit(edit));

                if !state.work.editing {
                    state.error = Some("Properties worker is busy".into());
                }

                dialog.invalidate();
            }
            None => {}
        }
    }
}

impl State {
    pub(super) fn can_edit_name(&self) -> bool {
        self.tab == 0 && self.paths.len() == 1 && self.picker.is_none() && !self.work.editing
    }

    pub(super) fn name_active(&self) -> bool {
        self.editing_name && self.can_edit_name()
    }

    fn click(&mut self, frame: DialogFrame, x: i32, y: i32) -> Option<Action> {
        if frame.close().contains(x, y) || footer_button(frame, false).contains(x, y) {
            return Some(Action::Close);
        }

        if let Some(tab) = Tabs::new(frame.tabs(), TABS, self.tab).hit(x, y) {
            self.tab = tab;
            self.editing_name = false;
            self.picker = None;
            return None;
        }

        if self.work.editing {
            return None;
        }

        let page = Page(frame.content());

        if let Some(picker) = &self.picker {
            let edit = picker.click(self, page, x, y)?;
            self.picker = None;
            return edit.map(Action::Edit);
        }

        if footer_button(frame, true).contains(x, y) {
            return self.apply();
        }

        match self.tab {
            0 => self.click_general(page, x, y),
            1 => {
                self.click_permissions(page, x, y);
                None
            }
            2 => self.click_details(page, x, y),
            _ => {
                if let Some(data) = self.data.as_ref()
                    && data.storage.len() > 1
                    && page.form(0, 40).action().contains(x, y)
                {
                    self.storage_index = (self.storage_index + 1) % data.storage.len();
                }

                None
            }
        }
    }

    fn click_general(&mut self, page: Page, x: i32, y: i32) -> Option<Action> {
        if self.paths.len() == 1 && page.name().contains(x, y) {
            self.focus_name();
            return None;
        }

        self.editing_name = false;
        let location = self.paths[0].parent();

        if page.form(105, 48).action().contains(x, y)
            && self.paths.iter().all(|path| path.parent() == location)
        {
            return location.map(|path| Action::Containing(path.to_owned()));
        }

        if page.form(153, 48).action().contains(x, y)
            && self
                .data
                .as_ref()
                .is_some_and(|data| data.choices.is_some())
        {
            self.open_picker(Kind::Application);
        }

        if self.work.scanning && page.form(273, 34).action().contains(x, y) {
            self.stop.store(true, Ordering::Relaxed);
        }

        None
    }

    fn click_permissions(&mut self, page: Page, x: i32, y: i32) {
        let Some(data) = &self.data else { return };

        for (group, kind) in [(false, Kind::Owner), (true, Kind::Group)] {
            if page.owner(group).contains(x, y) {
                self.open_picker(kind);
                return;
            }
        }

        if data.entries.iter().all(|entry| entry.link.is_some()) {
            return;
        }

        if page.row(314, 54).contains(x, y) {
            if data.entries.iter().any(|entry| entry.directory) {
                self.recursive = !self.recursive;
            } else if data.entries.iter().all(|entry| entry.regular) {
                self.toggle(0o100);
            }

            return;
        }

        for class in 0..3 {
            for right in 0..3 {
                if page.permission(class, right).contains(x, y) {
                    self.toggle(permission_bit(class, right));
                    return;
                }
            }
        }
    }

    fn click_details(&self, page: Page, x: i32, y: i32) -> Option<Action> {
        let data = self.data.as_ref()?;
        let [entry] = data.entries.as_slice() else {
            return None;
        };

        if !entry.regular {
            return None;
        }

        [(244, Checksum::Sha256), (288, Checksum::Md5)]
            .into_iter()
            .find_map(|(offset, algorithm)| {
                page.form(offset, 44)
                    .action()
                    .contains(x, y)
                    .then(|| Action::Edit(Edit::Checksum(self.paths[0].clone(), algorithm)))
            })
    }

    fn focus_name(&mut self) {
        if !self.editing_name {
            self.name.select_all();
            self.name.restart_caret(stilra_app::wl::monotonic_ns());
            self.editing_name = true;
        }
    }

    fn key(&mut self, event: KeyEvent) -> Option<Action> {
        if event.sym == keymap::ESC {
            if self.picker.take().is_none() {
                return Some(Action::Close);
            }

            return None;
        }

        if self.work.editing {
            return None;
        }

        if self.picker.is_some() {
            match event.sym {
                keymap::UP | keymap::DOWN => {
                    if let Some(picker) = &mut self.picker {
                        picker
                            .list
                            .step(if event.sym == keymap::UP { -1 } else { 1 });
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
                self.tab = (self.tab
                    + if event.mods.shift() {
                        TABS.len() - 1
                    } else {
                        1
                    })
                    % TABS.len();
                self.editing_name = false;
            }
            keymap::F2 if self.tab == 0 && self.paths.len() == 1 => self.focus_name(),
            key if self.tab == 0
                && event.mods.alt()
                && key == b'c' as u32
                && self
                    .data
                    .as_ref()
                    .is_some_and(|data| data.choices.is_some()) =>
            {
                self.open_picker(Kind::Application)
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

    fn apply(&self) -> Option<Action> {
        self.data.as_ref()?;

        let edit = match self.tab {
            0 if self.paths.len() == 1 && self.name.value() != filename(&self.paths[0]) => {
                Edit::Rename(self.paths[0].clone(), self.name.value().to_owned())
            }
            1 if self.changed_mask != 0 => Edit::Mode {
                paths: self.paths.clone(),
                mask: self.changed_mask,
                mode: self.mode,
                recursive: self.recursive,
            },
            _ => return None,
        };

        Some(Action::Edit(edit))
    }
}
