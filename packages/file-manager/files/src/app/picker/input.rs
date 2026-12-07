use super::{App, Kind, Mode, Path, PathBuf, PointerTarget, Target};

impl App {
    pub(in crate::app) fn picker_pointer_target(&self, x: i32, y: i32) -> PointerTarget {
        let Some(picker) = &self.picker else {
            return PointerTarget::Outside;
        };

        if let Some(save) = picker.save.as_ref().filter(|save| save.replacing()) {
            return PointerTarget::Captured(save.replace_button(x, y).map(Target::Replace));
        }

        if let Some((area, dropdown)) = picker.dropdown {
            if let Some(focus) = picker.menu {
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

        if !self.layout.footer.contains(x, y) {
            return PointerTarget::Outside;
        }

        PointerTarget::Captured(
            picker
                .buttons
                .iter()
                .position(|button| button.contains(x, y))
                .filter(|&index| index == 0 || self.picker_enabled())
                .map(Target::Footer),
        )
    }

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
        if self
            .picker
            .as_ref()
            .is_some_and(|picker| picker.save.is_some())
        {
            let folder = self.current().to_owned();
            let save = self
                .picker
                .as_mut()
                .and_then(|picker| picker.save.as_mut())
                .expect("save mode");
            if let Some(path) = activated {
                if let Some(name) = path.file_name() {
                    *save = super::save::Save::new(name);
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
            Mode::Directory(_) => vec![self.current().to_owned()],
            Mode::Single if activated.is_some() => activated.into_iter().collect(),
            _ => self.selected_paths(),
        };

        paths.retain(|path| match picker.mode() {
            Mode::Directory(_) | Mode::Directories => path.is_dir(),
            _ => picker.accepts(path) && path.is_file(),
        });

        if picker.mode() == Mode::Single {
            paths.truncate(1);
        }

        if !paths.is_empty() {
            self.picker.as_mut().expect("active picker").result = paths;
            self.window.closed = true;
        }
    }

    fn finish_save(&mut self, path: PathBuf) {
        self.picker.as_mut().expect("active picker").result = vec![path];
        self.window.closed = true;
    }

    pub(in crate::app) fn picker_click(&mut self, x: i32, y: i32) -> bool {
        let Some(picker) = &mut self.picker else {
            return false;
        };

        picker.focus = 0;

        if let Some(save) = &mut picker.save {
            if save.replacing() {
                if let Some(path) = save.replace_click(x, y) {
                    self.finish_save(path);
                }

                self.invalidate();
                return true;
            }

            let focused = save.focus_at(self.layout.footer, x, y);
            self.damage.add(self.layout.footer);

            if focused {
                return true;
            }
        }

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
        use super::super::bindings::{DOWN, ESC, TAB, UP};
        let enabled = self.picker_enabled();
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

            if save.focused {
                match event.sym {
                    0xff0d | 0xff8d => {
                        if enabled {
                            self.confirm_picker(None);
                        }

                        return true;
                    }
                    TAB | 0xfe20 => {
                        save.focused = false;
                        self.damage.add(self.layout.footer);
                    }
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
            if matches!(event.sym, TAB | 0xfe20) {
                let step = if event.mods.shift() || event.sym == 0xfe20 {
                    3
                } else {
                    1
                };

                loop {
                    picker.focus = (picker.focus + step) % 4;

                    if (picker.focus != 1 || !picker.request.types.is_empty())
                        && (picker.focus != 3 || enabled)
                    {
                        break;
                    }
                }

                self.damage.add(self.layout.footer);
                return true;
            }

            if picker.focus != 0 && matches!(event.sym, 0xff0d | 0xff8d | 0x20) {
                match picker.focus {
                    1 => {
                        picker.menu = Some(picker.filter);
                        self.invalidate();
                    }
                    2 => self.window.closed = true,
                    3 if enabled => self.confirm_picker(None),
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
