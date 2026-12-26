use super::{App, Focus, Kind, Mode, Path, PathBuf, Picker};

mod key;
mod pointer;

impl Picker {
    pub(super) fn has_selection(
        &self,
        entries: &files_core::Entries,
        filter: &crate::app::filter::Filter,
        hidden: bool,
    ) -> bool {
        entries.selection().any(|id| {
            let (Some(name), Some(kind)) = (entries.name(id), entries.kind(id)) else {
                return false;
            };
            if !hidden && name.as_encoded_bytes().starts_with(b".") || !filter.matches(name) {
                return false;
            }
            if self.mode().directories_only() {
                matches!(kind, Kind::Directory | Kind::Link)
            } else {
                matches!(kind, Kind::File | Kind::Link) && self.accepts(Path::new(name))
            }
        })
    }

    pub(in crate::app) fn page_filter(&mut self, notches: f64, pixels: f64, stop: bool) -> bool {
        let (Some(focus), Some((_, dropdown))) = (self.menu, self.dropdown) else {
            return false;
        };
        self.page_scroll += if notches != 0. { notches } else { pixels / 48. };
        let pages = self.page_scroll.trunc() as i32;
        if pages != 0 {
            self.menu = Some(dropdown.page(focus, pages));
        }
        self.page_scroll = if stop { 0. } else { self.page_scroll.fract() };
        true
    }

    pub(super) fn checked(
        &mut self,
        closed: &mut bool,
        generation: u64,
        selection: &[PathBuf],
        result: std::io::Result<Vec<PathBuf>>,
    ) -> std::io::Result<()> {
        if let Some(check) = self.checking.take()
            && !*closed
            && check.generation == generation
            && check.filter == self.filter
            && check.selection == selection
        {
            self.finish(closed, result?);
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, closed: &mut bool, paths: Vec<PathBuf>) {
        if !*closed && !paths.is_empty() {
            self.result = paths;
            *closed = true;
        }
    }
}

impl App {
    pub(in crate::app) fn picker_enabled(&self) -> bool {
        self.picker.as_ref().is_some_and(|picker| {
            if let Some(save) = &picker.save {
                return save.filename().is_some();
            }

            if matches!(picker.mode(), Mode::Directory(_)) {
                return true;
            }
            picker.has_selection(&self.list.entries, &self.filter, self.settings.hidden)
        })
    }

    pub(in crate::app) fn save_checked(
        &mut self,
        token: u64,
        path: PathBuf,
        result: std::io::Result<bool>,
    ) {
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
        if save.pending != Some((token, self.navigation.generation, picker.filter))
            || save.filename().and_then(Path::file_name) != path.file_name()
        {
            return;
        }
        save.pending = None;
        match result {
            Ok(true) => save.confirm_replacement(path),
            Ok(false) => self.finish_save(path),
            Err(error) => self.report(format!("{error} ({})", path.display())),
        }
        self.invalidate();
    }

    pub(in crate::app) fn confirm_picker(&mut self, activated: Option<PathBuf>) {
        if self.window.closed || self.navigation.pending.is_some() {
            return;
        }

        if self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.save.is_some())
        {
            let folder = self.current().to_owned();
            let picker = self.picker.as_mut().expect("active picker");
            let save = picker.save.as_mut().expect("save mode");
            if let Some(path) = activated {
                if let Some(name) = path.file_name() {
                    *save = super::save::Save::new(name);
                    picker.focus = Focus::Name;
                }
            } else if let Some(name) = save.filename() {
                self.status.clear();
                let path = folder.join(name);
                save.pending = None;
                let token = crate::app::next_token();
                if self.lanes.load(
                    token,
                    self.mounts.device(&folder),
                    files_ops::lanes::Priority::Visible,
                    files_ops::loader::Task::CheckSave(path),
                ) {
                    save.pending = Some((token, self.navigation.generation, picker.filter));
                } else {
                    self.report("Could not queue save check".into());
                }
            }

            self.invalidate();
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
            self.picker.as_mut().expect("active picker").checking = Some(check);
        } else {
            self.report("Could not check selection".into());
        }
    }

    pub(in crate::app) fn picker_checked(
        &mut self,
        token: u64,
        result: std::io::Result<Vec<PathBuf>>,
    ) {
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

    fn finish_save(&mut self, path: PathBuf) {
        self.picker
            .as_mut()
            .expect("active picker")
            .finish(&mut self.window.closed, vec![path]);
    }

    pub(in crate::app) fn picker_click(&mut self, x: i32, y: i32) -> bool {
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
        self.list.entries.clear_selection();
        self.list.cursor = None;
        self.list.anchor = None;
        self.list.scroll = 0;
        self.apply_filter();
    }
}
