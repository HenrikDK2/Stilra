use std::{
    cell::Cell,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use stilra_app::{
    text_field,
    ui::{
        Brush, IconKind, Rect, TextEdit,
        widgets::{ConfirmDialog, Decision, Modal, TextField},
    },
    wl::KeyEvent,
};
use stilra_os::filename::is_single_component;

use super::super::{bindings, layout::Layout, ops_ui::Layer};

pub(super) struct Save {
    name: TextEdit,
    native_name: Option<OsString>,
    replace: Option<PathBuf>,
    dialog: ConfirmDialog,
    footer: Cell<Rect>,
}

impl Save {
    pub fn new(name: &OsStr) -> Self {
        let native_name = name.to_str().is_none().then(|| name.to_owned());
        let mut name = TextEdit::new(name.to_string_lossy().into_owned(), 0);
        name.select_all();

        Self {
            name,
            native_name,
            replace: None,
            dialog: ConfirmDialog::new().icon(IconKind::Save).destructive(),
            footer: Cell::new(Rect::new(0, 0, 0, 0)),
        }
    }

    pub fn field(footer: Rect) -> Rect {
        Rect::new(footer.x + 12, footer.y + 7, (footer.width - 24).max(0), 30)
    }

    pub fn paint(&self, brush: &mut Brush, layout: Layout, focused: bool) {
        TextField::new(Self::field(layout.footer))
            .card()
            .rounded(9, 8)
            .placeholder("File name")
            .paint(brush, &self.name, focused);
    }

    /// Replace prompt on the shared modal: Cancel keeps default focus, the
    /// trailing Replace is destructive.
    pub fn paint_replace(&self, brush: &mut Brush, bounds: Rect, tint: [f32; 2], layer: Layer) {
        let Some(path) = self.replace.as_ref() else {
            return;
        };

        if layer.scrim() {
            Modal::paint_scrim(brush, bounds);
        }

        if !layer.card() {
            return;
        }

        let title = "Replace existing file?";
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let card = self.dialog.card(brush.text, bounds, title, &name);
        self.dialog
            .paint_card_feedback(brush, card, (title, &name), "Replace", tint);
        self.footer.set(self.dialog.footer(card));
    }

    pub fn edit(&mut self, event: KeyEvent) -> bool {
        let handled = text_field::key(&mut self.name, event);
        self.changed();

        handled
    }

    pub fn text_edit(&mut self) -> &mut TextEdit {
        &mut self.name
    }

    /// Caret and selection changes preserve the original native filename bytes.
    pub fn changed(&mut self) {
        if self
            .native_name
            .as_ref()
            .is_some_and(|native| native.to_string_lossy() != self.name.value())
        {
            self.native_name = None;
        }
    }

    pub fn filename(&self) -> Option<&Path> {
        let path = Path::new(
            self.native_name
                .as_deref()
                .unwrap_or_else(|| OsStr::new(self.name.value())),
        );
        is_single_component(path.as_os_str()).then_some(path)
    }

    pub fn choose(&mut self, folder: &Path) -> Option<PathBuf> {
        let path = folder.join(self.filename()?);

        match path.symlink_metadata() {
            Ok(existing) if existing.is_file() || existing.is_symlink() && path.is_file() => {
                self.replace = Some(path);
                self.dialog.focus_on(Decision::Cancel);
                self.footer.set(Rect::new(0, 0, 0, 0));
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
        self.dialog
            .hit(x, y, self.footer.get())
            .map(|choice| usize::from(choice == Decision::Accept))
    }

    pub fn replace_key(&mut self, event: KeyEvent) -> Option<PathBuf> {
        let choice = match event.sym {
            0xff1b => Decision::Cancel,
            bindings::TAB | bindings::ISO_LEFT_TAB | bindings::LEFT | bindings::RIGHT => {
                self.dialog.move_focus();
                return None;
            }
            0xff0d | 0xff8d | 0x20 => self.dialog.activate()?,
            _ => return None,
        };

        self.decide(choice)
    }

    pub fn replace_click(&mut self, x: i32, y: i32) -> Option<PathBuf> {
        let choice = self.dialog.hit(x, y, self.footer.get())?;
        self.decide(choice)
    }

    fn decide(&mut self, choice: Decision) -> Option<PathBuf> {
        self.replace.take().filter(|_| choice == Decision::Accept)
    }
}
