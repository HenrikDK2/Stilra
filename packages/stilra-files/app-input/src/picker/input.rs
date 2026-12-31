use files_app_nav::prelude::*;
use std::path::{Path, PathBuf};

use files_app_state::{App, Host};
use files_core::Kind;
use stilra_desktop_picker::file_picker::Mode;

use super::Focus;

pub mod key;

pub trait PickerInputImpl {
    fn save_checked(&mut self, token: u64, path: PathBuf, result: std::io::Result<bool>);
    fn confirm_picker(&mut self, activated: Option<PathBuf>);
    fn picker_checked(&mut self, token: u64, result: std::io::Result<Vec<PathBuf>>);
    fn confirm_picker_save(&mut self, activated: Option<PathBuf>);
    fn finish_save(&mut self, path: PathBuf);
    fn picker_click(&mut self, x: i32, y: i32) -> bool;
    fn reset_picker_filter(&mut self);
}

impl<D: Host> PickerInputImpl for App<D> {
    fn save_checked(&mut self, token: u64, path: PathBuf, result: std::io::Result<bool>) {
        if self.window.closed
            || self.navigation.pending.is_some()
            || path.parent() != Some(self.current())
        {
            return;
        }

        let Some(picker) = &mut self.picker else {
            return;
        };
        let Some(save) = &mut picker.save else {
            return;
        };
        if !save.accept_check((token, self.navigation.generation, picker.filter), &path) {
            return;
        }

        match result {
            Ok(true) => save.confirm_replacement(path),
            Ok(false) => self.finish_save(path),
            Err(error) => self.report(format!("{error} ({})", path.display())),
        }

        self.invalidate();
    }

    fn confirm_picker(&mut self, activated: Option<PathBuf>) {
        if self.window.closed || self.navigation.pending.is_some() {
            return;
        }

        if self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.save.is_some())
        {
            self.confirm_picker_save(activated);
            return;
        }

        let Some(picker) = &self.picker else {
            return;
        };

        let generation = self.navigation.generation;
        if picker
            .checking
            .as_ref()
            .is_some_and(|check| check.generation == generation)
        {
            return;
        }
        let mut paths = match picker.mode() {
            Mode::Directory(_) => vec![self.current().to_owned()],
            Mode::Single if activated.is_some() => activated
                .into_iter()
                .filter(|p| picker.accepts(p))
                .collect(),
            _ if self.input.sidebar_focused => Vec::new(),
            mode => {
                let entries = &self.list.entries;
                let dirs = mode.directories_only();
                entries
                    .visible()
                    .iter()
                    .copied()
                    .filter(|&id| entries.selected(id))
                    .filter_map(|id| {
                        let (kind, name) = (entries.kind(id)?, entries.name(id)?);
                        if !dirs && !picker.accepts(Path::new(name)) {
                            return None;
                        }
                        match (dirs, kind) {
                            (true, Kind::Directory) | (false, Kind::File) | (_, Kind::Link) => {
                                Some(self.current().join(name))
                            }
                            _ => None,
                        }
                    })
                    .collect()
            }
        };

        if picker.mode() == Mode::Single {
            paths.truncate(1);
        }

        let Some(first) = paths.first() else {
            return;
        };
        if self.lanes.load(
            generation,
            self.mounts.device(first),
            files_ops::lanes::Priority::Visible,
            files_ops::loader::Task::CheckPicker(picker.mode(), paths),
        ) {
            let check = super::Check {
                generation,
                filter: picker.filter,
                selection: self.selected_paths(),
            };
            if let Some(picker) = self.picker.as_mut() {
                picker.checking = Some(check);
            }
        } else {
            self.report("Could not check selection".into());
        }
    }

    fn picker_checked(&mut self, token: u64, result: std::io::Result<Vec<PathBuf>>) {
        if token != self.navigation.generation
            || self.navigation.pending.is_some()
            || self.window.closed
        {
            return;
        }
        let selection = self.selected_paths();
        if let Some(picker) = self.picker.as_mut()
            && let Err(error) = picker.checked(&mut self.window.closed, token, &selection, result)
        {
            self.report(format!("Could not check selection: {error}"));
        }
    }

    fn confirm_picker_save(&mut self, activated: Option<PathBuf>) {
        let folder = self.current().to_owned();
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let Some(save) = picker.save.as_mut() else {
            return;
        };
        if let Some(token) = save.cancel_check() {
            self.lanes.cancel(token);
        }

        if let Some(path) = activated {
            if let Some(name) = path.file_name() {
                *save = super::save::Save::new(name);
                picker.focus = Focus::Name;
            }
        } else if let Some(name) = save.filename() {
            self.status.clear();
            let path = folder.join(name);
            let token = crate::app::next_token();
            if self.lanes.load(
                token,
                self.mounts.device(&folder),
                files_ops::lanes::Priority::Visible,
                files_ops::loader::Task::CheckSave(path),
            ) {
                save.checking((token, self.navigation.generation, picker.filter));
            } else {
                self.report("Could not queue save check".into());
            }
        }

        self.invalidate();
    }

    fn finish_save(&mut self, path: PathBuf) {
        if let Some(picker) = self.picker.as_mut() {
            picker.finish(&mut self.window.closed, vec![path]);
        }
    }

    fn picker_click(&mut self, x: i32, y: i32) -> bool {
        let Some(picker) = &mut self.picker else {
            return false;
        };

        if let Some(save) = &mut picker.save {
            if save.replacing() {
                if let Some(path) = save.replace_click(x, y) {
                    self.finish_save(path);
                }

                self.invalidate();
                return true;
            }

            let focused = super::save::Save::field(self.layout.footer).contains(x, y);
            self.damage.add(self.layout.footer);

            if focused && picker.menu.is_none() {
                picker.focus = Focus::Name;
                if self.pathbar.edit.take().is_some() {
                    self.damage.add(self.layout.path);
                }
                if self.filter.close(&mut self.list.entries) {
                    self.path_text_changed(false);
                }
                self.text_pointer(stilra_app::wl::PointerEvent::Button {
                    pressed: true,
                    button: stilra_app::wl::BUTTON_LEFT,
                    x: f64::from(x),
                    y: f64::from(y),
                });
                return true;
            }
        }

        picker.focus = Focus::List;

        if let Some((area, dropdown)) = picker.dropdown {
            if let Some(focus) = picker.menu.take() {
                if let Some((delta, _)) = dropdown
                    .page_buttons(focus)
                    .find(|(_, area)| area.contains(x, y))
                {
                    picker.menu = Some(dropdown.page(focus, delta));
                } else if let Some((index, _)) = dropdown
                    .options(focus)
                    .find(|(_, area)| area.contains(x, y))
                {
                    picker.filter = index;
                    self.reset_picker_filter();
                }

                self.invalidate();
                return true;
            }

            if area.contains(x, y) {
                picker.page_scroll = 0.;
                picker.menu = Some(picker.filter);
                self.invalidate();
                return true;
            }
        }

        if picker.buttons[0].contains(x, y) {
            self.window.closed = true;
        } else if picker.buttons[1].contains(x, y) && self.picker_enabled() {
            self.confirm_picker(None);
        }

        self.layout.footer.contains(x, y)
    }

    fn reset_picker_filter(&mut self) {
        self.cancel_save_check();
        self.list.entries.clear_selection();
        self.list.cursor = None;
        self.list.anchor = None;
        self.list.scroll = 0;
        self.apply_filter();
    }
}
