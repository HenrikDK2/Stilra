use super::{App, Focus, Kind, Mode, Path, PathBuf, Picker, PointerTarget, Rect, Target};

impl Picker {
    pub(super) fn finish(&mut self, closed: &mut bool, paths: Vec<PathBuf>) {
        if !*closed && !paths.is_empty() {
            self.result = paths;
            *closed = true;
        }
    }

    pub(in crate::app) fn pointer_target(
        &self,
        footer: Rect,
        x: i32,
        y: i32,
        enabled: impl FnOnce() -> bool,
    ) -> PointerTarget {
        if let Some(save) = self.save.as_ref().filter(|save| save.replacing()) {
            return PointerTarget::Captured(save.replace_button(x, y).map(Target::Replace));
        }

        if let Some((area, dropdown)) = self.dropdown {
            if let Some(focus) = self.menu {
                return PointerTarget::Captured(
                    dropdown
                        .options(focus)
                        .find(|(_, row)| row.contains(x, y))
                        .map(|(index, _)| Target::Option(index)),
                );
            }

            if area.contains(x, y) {
                return PointerTarget::Captured(Some(Target::Filter));
            }
        }

        if !footer.contains(x, y) {
            return PointerTarget::Outside;
        }

        if self.save.is_some() && super::save::Save::field(footer).contains(x, y) {
            return PointerTarget::Text;
        }

        PointerTarget::Captured(
            self.buttons
                .iter()
                .position(|button| button.contains(x, y))
                .filter(|&index| index == 0 || enabled())
                .map(Target::Footer),
        )
    }
}

impl App {
    pub(in crate::app) fn picker_enabled(&self) -> bool {
        self.picker.as_ref().is_some_and(|picker| {
            if let Some(save) = &picker.save {
                return save.filename().is_some();
            }

            matches!(picker.mode(), Mode::Directory(_))
                || self.list.entries.visible().iter().any(|&id| {
                    self.list.entries.selected(id)
                        && self.list.entries.kind(id).is_some_and(|kind| {
                            if picker.mode().directories_only() {
                                matches!(kind, Kind::Directory | Kind::Link)
                            } else {
                                matches!(kind, Kind::File | Kind::Link)
                                    && self
                                        .list
                                        .entries
                                        .name(id)
                                        .is_some_and(|name| picker.accepts(Path::new(name)))
                            }
                        })
                })
        })
    }

    pub(in crate::app) fn confirm_picker(&mut self, activated: Option<PathBuf>) {
        if self.window.closed {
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
            } else if let Some(path) = save.choose(&folder) {
                self.finish_save(path);
            }

            self.invalidate();
            return;
        }

        let Some(picker) = &self.picker else {
            return;
        };

        let mut paths = match picker.mode() {
            Mode::Directory(_) => Some(self.current().to_owned())
                .filter(|p| p.is_dir())
                .into_iter()
                .collect(),
            Mode::Single if activated.is_some() => activated
                .into_iter()
                .filter(|p| picker.accepts(p) && p.is_file())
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
                            (true, Kind::Directory) | (false, Kind::File) => {
                                Some(self.current().join(name))
                            }
                            (true, Kind::Link) => {
                                Some(self.current().join(name)).filter(|p| p.is_dir())
                            }
                            (false, Kind::Link) => {
                                Some(self.current().join(name)).filter(|p| p.is_file())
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

        self.picker
            .as_mut()
            .expect("active picker")
            .finish(&mut self.window.closed, paths);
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
                if let Some((index, _)) = dropdown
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

    pub(in crate::app) fn picker_key(&mut self, event: stilra_app::wl::KeyEvent) -> bool {
        use super::super::bindings::{DOWN, ESC, ISO_LEFT_TAB, TAB, UP};
        let enabled = self.picker_enabled();
        let name_active = matches!(
            self.focused_text_edit(),
            Some((super::super::pathbar::EditTarget::Save, _))
        );
        let Some(picker) = &mut self.picker else {
            return false;
        };

        if let Some(save) = &mut picker.save {
            if save.replacing() {
                if let Some(path) = save.replace_key(event) {
                    self.finish_save(path);
                }

                self.invalidate();
                return true;
            }

            if name_active {
                match event.sym {
                    0xff0d | 0xff8d => {
                        if enabled {
                            self.confirm_picker(None);
                        }

                        return true;
                    }
                    TAB | ISO_LEFT_TAB => {}
                    _ if !event.mods.alt() && save.edit(event) => {
                        self.damage.add(self.layout.footer);
                        return true;
                    }
                    _ => {}
                }
            }
        }

        if let Some(focus) = picker.menu {
            match event.sym {
                ESC => picker.menu = None,
                UP => picker.menu = Some(focus.saturating_sub(1)),
                DOWN => picker.menu = Some((focus + 1).min(picker.request.types.len())),
                0xff0d | 0xff8d => {
                    picker.menu = None;
                    picker.filter = focus;
                    self.reset_picker_filter();
                }
                _ => {}
            }

            self.invalidate();
            return true;
        }

        if event.sym == ESC && self.pathbar.edit.is_none() && self.filter.query.is_none() {
            self.window.closed = true;
            return true;
        }

        if self.pathbar.edit.is_none() && self.filter.query.is_none() {
            if matches!(event.sym, TAB | ISO_LEFT_TAB) {
                picker.tab(event.mods.reverse_tab(event.sym), enabled);
                self.damage.add(self.layout.footer);
                return true;
            }

            if picker.focus != Focus::List && matches!(event.sym, 0xff0d | 0xff8d | 0x20) {
                match picker.focus {
                    Focus::Filter => {
                        picker.menu = Some(picker.filter);
                        self.invalidate();
                    }
                    Focus::Cancel => self.window.closed = true,
                    Focus::Submit if enabled => self.confirm_picker(None),
                    _ => {}
                }

                return true;
            }
        }

        if picker.mode().multiple_selection()
            && event.sym == u32::from(b' ')
            && event.mods.ctrl()
            && !self.input.sidebar_focused
            && self.pathbar.edit.is_none()
            && self.filter.query.is_none()
            && let Some(index) = self.list.cursor
        {
            self.list.choose(index, self.layout, true, false);
            self.list_changed();
            return true;
        }

        false
    }

    fn reset_picker_filter(&mut self) {
        self.list.entries.clear_selection();
        self.list.cursor = None;
        self.list.anchor = None;
        self.list.scroll = 0;
        self.apply_filter();
    }
}
