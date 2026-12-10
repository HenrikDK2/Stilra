use std::{
    cell::Cell,
    ffi::{OsStr, OsString},
    path::{Component, Path, PathBuf},
};

use stilra_app::{
    text_field,
    ui::{
        Brush, Rect, TextEdit,
        interact::State,
        widgets::{Button, Modal, TextField},
    },
    wl::KeyEvent,
};

use super::super::{layout::Layout, ops_ui::Layer};

pub(super) struct Save {
    name: TextEdit,
    native_name: Option<OsString>,
    pub focused: bool,
    replace: Option<PathBuf>,
    replace_focused: bool,
    buttons: Cell<[Rect; 2]>,
}

impl Save {
    pub fn new(name: &OsStr) -> Self {
        let native_name = name.to_str().is_none().then(|| name.to_owned());
        let mut name = TextEdit::new(name.to_string_lossy().into_owned(), 0);
        name.select_all();

        Self {
            name,
            native_name,
            focused: true,
            replace: None,
            replace_focused: false,
            buttons: Cell::new([Rect::new(0, 0, 0, 0); 2]),
        }
    }

    fn field(footer: Rect) -> Rect {
        Rect::new(footer.x + 12, footer.y + 7, (footer.width - 24).max(0), 30)
    }

    pub fn paint(&mut self, brush: &mut Brush, layout: Layout) {
        TextField::new(Self::field(layout.footer))
            .card()
            .rounded(9, 8)
            .placeholder("File name")
            .paint(brush, &self.name, self.focused);
    }

    /// Replace prompt on the shared modal: Cancel keeps default focus, the
    /// trailing Replace is destructive.
    pub fn paint_replace(&self, brush: &mut Brush, bounds: Rect, tint: [f32; 2], layer: Layer) {
        let Some(path) = self.replace.as_ref() else {
            return;
        };

        if layer.scrim() {
            brush.painter.fill(bounds, 0, brush.theme.shadow);
        }

        if !layer.card() {
            return;
        }

        let modal = Modal::new(bounds, Modal::WIDTH, 1, Modal::BODY_LINE);
        modal.paint(brush, "Replace existing file?");
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let content = modal.content();
        brush.label_left(&name, Modal::BODY, content, brush.theme.text2);

        let buttons = modal.buttons();
        let focused = usize::from(self.replace_focused);

        for (index, label) in ["Cancel", "Replace"].into_iter().enumerate() {
            let button = Button::new(buttons[index], label)
                .radius(8)
                .focus_gap(0)
                .focus_amount(if index == focused { 1.0 } else { 0.0 })
                .pointer_tint(tint[index]);
            let button = if index == 1 {
                button.destructive()
            } else {
                button
            };
            button.paint(brush, State::default());
        }

        self.buttons.set(buttons);
    }

    pub fn focus_at(&mut self, area: Rect, x: i32, y: i32) -> bool {
        self.focused = Self::field(area).contains(x, y);
        self.focused
    }

    pub fn edit(&mut self, event: KeyEvent) -> bool {
        let handled = text_field::key(&mut self.name, event);

        if self
            .native_name
            .as_ref()
            .is_some_and(|native| native.to_string_lossy() != self.name.value())
        {
            self.native_name = None;
        }

        handled
    }

    pub fn filename(&self) -> Option<&Path> {
        let path = Path::new(
            self.native_name
                .as_deref()
                .unwrap_or_else(|| OsStr::new(self.name.value())),
        );
        let Component::Normal(name) = path.components().next()? else {
            return None;
        };

        (name == path.as_os_str()).then_some(path)
    }

    pub fn choose(&mut self, folder: &Path) -> Option<PathBuf> {
        let path = folder.join(self.filename()?);

        match path.symlink_metadata() {
            Ok(existing) if existing.is_file() || existing.is_symlink() && path.is_file() => {
                self.replace = Some(path);
                self.replace_focused = false;
                None
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(path),
            _ => None,
        }
    }

    pub fn replacing(&self) -> bool {
        self.replace.is_some()
    }

    pub fn replace_button(&self, x: i32, y: i32) -> Option<usize> {
        self.buttons
            .get()
            .iter()
            .position(|button| button.contains(x, y))
    }

    pub fn replace_key(&mut self, event: KeyEvent) -> Option<PathBuf> {
        match event.sym {
            0xff1b => {
                self.replace = None;
            }
            0xff09 | 0xfe20 | 0xff51 | 0xff53 => self.replace_focused = !self.replace_focused,
            0xff0d | 0xff8d | 0x20 => return self.replace.take().filter(|_| self.replace_focused),
            _ => {}
        }

        None
    }

    pub fn replace_click(&mut self, x: i32, y: i32) -> Option<PathBuf> {
        if self.buttons.get()[1].contains(x, y) {
            return self.replace.take();
        }

        if self.buttons.get()[0].contains(x, y) {
            self.replace = None;
        }

        None
    }
}
