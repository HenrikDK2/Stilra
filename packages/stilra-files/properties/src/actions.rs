use std::path::{Path, PathBuf};

use files_ops::properties::Edit;
use stilra_app::{
    text_field,
    ui::{Text, interact::PointerHit},
    wl::{
        BUTTON_LEFT, KeyEvent, PointerEvent,
        cursor_shapes::wp_cursor_shape_device_v1::Shape as CursorShape,
    },
};

use super::{
    Dialog, State, filename,
    pages::{Page, details::ALGORITHMS},
};

mod click;
mod hit;
mod keys;
#[cfg(test)]
mod tests;

pub(crate) use hit::Target;

pub enum Action {
    Close,
    Move,
    Containing(PathBuf),
    Edit(Edit),
    Calculate(usize),
    Copy(super::copy::Field),
}

pub struct PointerOutcome {
    pub cursor: Option<CursorShape>,
    pub action: Option<Action>,
}

impl Dialog {
    pub fn pointer_event(
        &mut self,
        text: &mut Text,
        animate: bool,
        event: PointerEvent,
    ) -> PointerOutcome {
        let frame = self.frame();
        let page = Page(frame.content());
        let state = &mut self.state;
        let point = event.position().map(|(x, y)| (x as i32, y as i32));
        let mut cursor = None;

        let action = match event {
            PointerEvent::Scroll { .. }
                if state.picker.is_some() || state.account_picker.is_some() =>
            {
                let moved = state.scroll_pickers(animate, event);
                state.pointer = Default::default();
                if moved {
                    self.invalidate();
                }

                return PointerOutcome {
                    cursor: None,
                    action: None,
                };
            }
            _ => {
                let hit = point.map_or(PointerHit::None, |(x, y)| state.hit(frame, x, y));
                let hover = matches!(hit, PointerHit::Text)
                    && point.is_some_and(|(x, y)| page.name().contains(x, y));
                let mut changed = std::mem::replace(&mut state.name_hover, hover) != hover;
                let now = stilra_sys::time::monotonic_ns();

                if point.is_some() {
                    cursor = Some(stilra_app::pointer::shape(hit));
                }

                let handle_text = state.name_active()
                    && text_field::pointer(&mut state.name, text, event)
                    || state
                        .account_picker
                        .as_mut()
                        .is_some_and(|picker| picker.pointer(text, event));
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
                    cursor = Some(stilra_app::pointer::shape(next));
                    action
                } else {
                    if !changed {
                        return PointerOutcome {
                            cursor,
                            action: None,
                        };
                    }
                    None
                }
            }
        };

        self.invalidate();
        PointerOutcome { cursor, action }
    }

    pub fn blur(&mut self) -> Option<Action> {
        self.state.account_picker = None;
        self.state.copy = Default::default();
        self.state.pointer = Default::default();
        let action = self.state.commit_name();
        self.invalidate();
        action
    }

    pub fn key_event(&mut self, event: KeyEvent) -> Option<Action> {
        self.state.pointer = Default::default();
        let action = self.state.key(event);
        self.invalidate();
        action
    }

    pub fn resolve_calculate(&mut self, index: usize) -> Edit {
        self.state.checksum_pending = Some(index);
        // The checksum gets its own flag; it replaces the dialog's once the lane accepts.
        Edit::Checksum(
            self.state.paths[0].clone(),
            ALGORITHMS[index].1,
            Default::default(),
        )
    }

    pub fn begin_edit(&mut self) -> u64 {
        self.state.error = None;
        self.state.token
    }

    pub fn finish_edit_submit(
        &mut self,
        accepted: bool,
        own_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    ) {
        self.state.work.editing = accepted;
        if accepted {
            self.state.copy = Default::default();
            self.state.restart_work(own_stop);
        } else {
            self.state.checksum_pending = None;
            self.state.error = Some("Properties worker is busy".into());
        }
        self.invalidate();
    }

    pub fn copy_value(&self, field: super::copy::Field) -> Option<String> {
        self.state.copy.value(field)
    }

    pub fn set_copy_status(&mut self, field: super::copy::Field, success: bool, now: u64) {
        self.state.copy.status.set(field, success, now);
        self.invalidate();
    }
}

impl State {
    pub(crate) fn can_edit_name(&self) -> bool {
        self.paths.len() == 1
            && self.picker.is_none()
            && self.account_picker.is_none()
            && !self.work.editing
    }

    pub(crate) fn name_active(&self) -> bool {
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
