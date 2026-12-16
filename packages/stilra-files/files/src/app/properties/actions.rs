use std::path::{Path, PathBuf};

use files_ops::{lanes::PropertyTask, properties::Edit};

use stilra_app::{
    text_field,
    ui::interact::PointerHit,
    wl::{BUTTON_LEFT, KeyEvent, PointerEvent},
};

use super::{
    App, State, filename,
    pages::{Page, details::ALGORITHMS},
};

use crate::app::navigation::Direction;

mod click;
mod hit;
mod keys;
#[cfg(test)]
mod tests;

pub(super) use hit::Target;

enum Action {
    Close,
    Move,
    Containing(PathBuf),
    Edit(Edit),
    Calculate(usize),
    Copy(super::copy::Field),
}

impl App {
    pub(in super::super) fn properties_pointer(&mut self, id: u64, event: PointerEvent) {
        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        let frame = dialog.frame();
        let page = Page(frame.content());
        let state = &mut dialog.state;

        let point = event.position().map(|(x, y)| (x as i32, y as i32));

        let action = match event {
            PointerEvent::Scroll { .. }
                if state.picker.is_some() || state.account_picker.is_some() =>
            {
                let animate = self.settings.animations == super::super::theme::Animations::On;

                let moved = state.scroll_pickers(animate, event);
                state.pointer = Default::default();

                if moved {
                    dialog.invalidate();
                }

                None
            }

            _ => {
                let hit = point.map_or(PointerHit::None, |(x, y)| state.hit(frame, x, y));
                let hover = matches!(hit, PointerHit::Text)
                    && point.is_some_and(|(x, y)| page.name().contains(x, y));
                let mut changed = std::mem::replace(&mut state.name_hover, hover) != hover;
                let now = stilra_sys::time::monotonic_ns();

                if point.is_some() {
                    self.seat.set_pointer_cursor(
                        self.window.cursor_shapes.as_ref(),
                        &self.window.shell.queue,
                        stilra_app::pointer::shape(hit),
                    );
                }

                let handle_text = state.name_active()
                    && text_field::pointer(&mut state.name, &mut self.text, event)
                    || state
                        .account_picker
                        .as_mut()
                        .is_some_and(|picker| picker.pointer(&mut self.text, event));
                changed |= handle_text;

                let activate = match event {
                    PointerEvent::Button {
                        button: BUTTON_LEFT,
                        pressed,
                        ..
                    } => {
                        let (updated, activated) = state.pointer.button(hit, pressed, now);
                        changed |= updated;
                        !handle_text && (activated.is_some() || pressed && hit.action().is_none())
                    }
                    _ => {
                        changed |= state.pointer.track(hit.action(), now);
                        false
                    }
                };

                if let Some((x, y)) = point.filter(|_| activate) {
                    let action = state.click(frame, x, y);
                    let next = state.hit(frame, x, y);
                    state.pointer.track(next.action(), now);
                    self.seat.set_pointer_cursor(
                        self.window.cursor_shapes.as_ref(),
                        &self.window.shell.queue,
                        stilra_app::pointer::shape(next),
                    );
                    action
                } else {
                    if !changed {
                        return;
                    }

                    None
                }
            }
        };

        dialog.invalidate();
        self.property_action(id, action);
    }

    pub(in super::super) fn blur_properties(&mut self, id: u64) {
        let Some(dialog) = self.properties.as_mut().filter(|dialog| dialog.id == id) else {
            return;
        };

        dialog.state.account_picker = None;
        dialog.state.copy = Default::default();
        dialog.state.pointer = Default::default();
        let action = dialog.state.commit_name();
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

        dialog.state.pointer = Default::default();
        let action = dialog.state.key(event);
        dialog.invalidate();
        self.property_action(id, action);
    }

    fn property_action(&mut self, id: u64, mut action: Option<Action>) {
        if let Some(Action::Calculate(index)) = action
            && let Some(dialog) = self.properties.as_mut()
        {
            dialog.state.checksum_pending = Some(index);
            // The checksum gets its own flag; it replaces the dialog's once the lane accepts.
            action = Some(Action::Edit(Edit::Checksum(
                dialog.state.paths[0].clone(),
                ALGORITHMS[index].1,
                Default::default(),
            )));
        }

        match action {
            Some(Action::Close) => self.close_properties(id),
            Some(Action::Move) => {
                if let (Some(dialog), Some(seat)) = (&self.properties, self.seat.wl_seat()) {
                    dialog.role.toplevel()._move(seat, self.seat.serial());
                }
            }
            Some(Action::Containing(path)) => {
                self.navigate(path, Direction::Visit);
            }
            Some(Action::Edit(edit)) => {
                let Some(dialog) = self.properties.as_mut() else {
                    return;
                };

                let state = &mut dialog.state;
                state.error = None;
                let own_stop = edit.stop_flag();
                state.work.editing = self.lanes.property(state.token, PropertyTask::Edit(edit));

                if state.work.editing {
                    state.copy = Default::default();
                    state.restart_work(own_stop);
                } else {
                    state.checksum_pending = None;
                    state.error = Some("Properties worker is busy".into());
                }

                dialog.invalidate();
            }
            Some(Action::Copy(index)) => {
                if let Some(value) = self
                    .properties
                    .as_ref()
                    .and_then(|dialog| dialog.state.copy.value(index))
                {
                    let success = self.copy_clipboard_text(&value);
                    if let Some(dialog) = &mut self.properties {
                        dialog.state.copy.status.set(
                            index,
                            success,
                            stilra_sys::time::monotonic_ns(),
                        );
                        dialog.invalidate();
                    }
                }
            }
            Some(Action::Calculate(_)) => {}
            None => {}
        }
    }
}

impl State {
    pub(super) fn can_edit_name(&self) -> bool {
        self.paths.len() == 1
            && self.picker.is_none()
            && self.account_picker.is_none()
            && !self.work.editing
    }

    pub(super) fn name_active(&self) -> bool {
        self.editing_name && self.can_edit_name()
    }

    fn focus_name(&mut self) {
        self.copy.focus = None;
        if !self.editing_name {
            let value = filename(&self.paths[0]);

            let stem = if self.entry().is_some_and(|entry| entry.directory) {
                value.len()
            } else {
                Path::new(&value)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map_or(value.len(), str::len)
            };
            self.name = stilra_app::ui::TextEdit::new(value, stem);
            self.name.restart_caret(stilra_app::wl::monotonic_ns());
            self.editing_name = true;
        }
    }

    fn commit_name(&mut self) -> Option<Action> {
        if !std::mem::take(&mut self.editing_name) {
            return None;
        }

        self.name.stop_caret();

        (self.name.value() != filename(&self.paths[0])).then(|| {
            Action::Edit(Edit::Rename(
                self.paths[0].clone(),
                self.name.value().to_owned(),
            ))
        })
    }

    fn apply(&self) -> Option<Action> {
        self.data.as_ref()?;

        let edit = match self.tab {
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
