use files_app_nav::prelude::*;
use files_app_state::{App, Host, pathbar::EditTarget};
use files_menu::bindings::{DOWN, ESC, ISO_LEFT_TAB, TAB, UP};

use super::{Focus, PickerInputImpl};

pub trait PickerKeyImpl {
    fn picker_key(&mut self, event: stilra_app::wl::KeyEvent) -> bool;
}

impl<D: Host> PickerKeyImpl for App<D> {
    fn picker_key(&mut self, event: stilra_app::wl::KeyEvent) -> bool {
        let enabled = self.picker_enabled();
        let name_active = matches!(self.focused_text_edit(), Some((EditTarget::Save, _)));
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
                        self.text_edit_changed(EditTarget::Save);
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
                        picker.page_scroll = 0.;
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
}
