use std::path::{Path, PathBuf};

use files_core::Kind;
use stilra_app::ui::{
    Brush, Rect,
    interact::State,
    text::Style,
    widgets::{DialogActions, Dropdown},
};

use stilra_desktop::MimeGlobs;
use stilra_desktop::file_picker::{Mode, PickerRequest};

use super::{App, layout::Layout};

pub(super) struct Picker {
    request: PickerRequest,
    mime: Option<MimeGlobs>,
    filter: usize,
    menu: Option<usize>,
    focus: usize,
    buttons: [Rect; 2],
    dropdown: Option<(Rect, Dropdown)>,
    pub result: Vec<PathBuf>,
}

impl Picker {
    pub fn new(request: PickerRequest) -> Self {
        let mime = request
            .types
            .iter()
            .any(|kind| kind.uses_mime())
            .then(MimeGlobs::installed);
        let filter = request.filter.min(request.types.len());

        Self {
            request,
            mime,
            filter,
            menu: None,
            focus: 0,
            buttons: [Rect::new(0, 0, 0, 0); 2],
            dropdown: None,
            result: Vec::new(),
        }
    }

    pub fn mode(&self) -> Mode {
        self.request.mode
    }

    fn label(&self, index: usize) -> &str {
        index.checked_sub(1).map_or("All supported files", |index| {
            &self.request.types[index].label
        })
    }

    fn accepts(&self, path: &Path) -> bool {
        let mime = self
            .mime
            .as_ref()
            .and_then(|globs| globs.lookup(path.file_name()?.to_str()?));
        match self.filter.checked_sub(1) {
            Some(index) => self.request.types[index].accepts(path, mime),
            None => {
                self.request.types.is_empty()
                    || self
                        .request
                        .types
                        .iter()
                        .any(|kind| kind.accepts(path, mime))
            }
        }
    }

    pub fn visible(&self, name: &Path, kind: Kind) -> bool {
        kind == Kind::Directory
            || kind == Kind::Link
            || (kind == Kind::File
                && !matches!(self.mode(), Mode::Directory(_))
                && self.accepts(name))
    }

    pub fn paint(&mut self, brush: &mut Brush, layout: Layout, enabled: bool, pointer: (i32, i32)) {
        let footer = layout.footer;
        brush.painter.line(
            Rect::new(footer.x, footer.y, footer.width, 1),
            brush.theme.separator,
        );
        let row = Rect::new(footer.x + 12, footer.y + 8, (footer.width - 24).max(0), 32);
        self.buttons = DialogActions::new(self.mode().label())
            .enabled(enabled)
            .focus(self.focus.checked_sub(2))
            .paint(brush, row);
        if self.request.types.is_empty() {
            return;
        }

        let right = self.buttons[0].x - 8;
        let width = brush
            .text
            .measure(self.label(self.filter), Style::new(13, 400))
            + 35;
        let width = width.min((right - row.x).max(0));
        let area = Rect::new(right - width, row.y, width, row.height);
        let dropdown = Dropdown::new(area, self.request.types.len() + 1).in_menu(layout.full);
        dropdown.paint(
            brush,
            self.label(self.filter),
            State {
                hover: area.contains(pointer.0, pointer.1),
                selected: self.menu.is_some(),
                focus: self.focus == 1,
                ..State::default()
            },
        );

        if let Some(focus) = self.menu {
            dropdown.paint_menu(
                brush,
                focus,
                |index| State {
                    focus: focus == index,
                    hover: dropdown.options(focus).any(|(option, area)| {
                        option == index && area.contains(pointer.0, pointer.1)
                    }),
                    ..State::default()
                },
                |index| self.label(index),
            );
        }

        self.dropdown = Some((area, dropdown));
    }
}

impl App {
    pub(super) fn picker_enabled(&self) -> bool {
        self.picker.as_ref().is_some_and(|picker| {
            matches!(picker.mode(), Mode::Directory(_))
                || self.list.entries.visible().iter().any(|&id| {
                    self.list.entries.selected(id)
                        && self
                            .list
                            .entries
                            .kind(id)
                            .is_some_and(|kind| matches!(kind, Kind::File | Kind::Link))
                        && self
                            .list
                            .entries
                            .name(id)
                            .is_some_and(|name| picker.accepts(Path::new(name)))
                })
        })
    }

    pub(super) fn confirm_picker(&mut self, activated: Option<PathBuf>) {
        let Some(picker) = &self.picker else {
            return;
        };

        let mut paths = match picker.mode() {
            Mode::Directory(_) => vec![self.current().to_owned()],
            Mode::Single if activated.is_some() => activated.into_iter().collect(),
            _ => self.selected_paths(),
        };

        paths.retain(|path| match picker.mode() {
            Mode::Directory(_) => path.is_dir(),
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

    pub(super) fn picker_click(&mut self, x: i32, y: i32) -> bool {
        let Some(picker) = &mut self.picker else {
            return false;
        };

        picker.focus = 0;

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

    pub(super) fn picker_key(&mut self, event: stilra_app::wl::KeyEvent) -> bool {
        use super::bindings::{DOWN, ESC, TAB, UP};
        let enabled = self.picker_enabled();
        let Some(picker) = &mut self.picker else {
            return false;
        };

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

        if picker.mode() == Mode::Multiple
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
