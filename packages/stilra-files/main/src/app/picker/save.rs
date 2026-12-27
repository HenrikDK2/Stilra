use std::{
    borrow::Cow,
    cell::Cell,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

use stilra_app::{
    text_field,
    ui::{
        Brush, IconKind, Rect, Text, TextEdit,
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
    pending: Option<((u64, u64, usize), String)>,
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
            pending: None,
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

    const TITLE: &str = "Replace existing file?";

    pub fn replacement(&self, text: &mut Text, bounds: Rect) -> Option<(Rect, Cow<'_, str>)> {
        let name = self
            .replace
            .as_ref()?
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        Some((self.dialog.card(text, bounds, Self::TITLE, &name), name))
    }

    /// Replace prompt on the shared modal: Cancel keeps default focus, the
    /// trailing Replace is destructive.
    pub fn paint_replace(
        &self,
        brush: &mut Brush,
        (bounds, dialog): (Rect, Rect),
        tint: [f32; 2],
        layer: Layer,
    ) {
        if !self.replacing() {
            return;
        }

        if layer.scrim() {
            Modal::paint_scrim(brush, bounds);
        }

        if layer.card()
            && let Some((card, name)) = self.replacement(brush.text, dialog)
        {
            self.dialog
                .paint_card_feedback(brush, card, (Self::TITLE, &name), "Replace", tint);
            self.footer.set(self.dialog.footer(card));
        }
    }

    pub fn edit(&mut self, event: KeyEvent) -> bool {
        text_field::key(&mut self.name, event)
    }

    pub fn text_edit(&mut self) -> &mut TextEdit {
        &mut self.name
    }

    /// Caret and selection changes preserve the original native filename bytes.
    pub fn changed(&mut self) -> Option<u64> {
        if self
            .native_name
            .as_ref()
            .is_some_and(|native| native.to_string_lossy() != self.name.value())
        {
            self.native_name = None;
        }

        self.pending
            .take_if(|(_, name)| name != self.name.value())
            .map(|(key, _)| key.0)
    }

    pub fn cancel_check(&mut self) -> Option<u64> {
        self.pending.take().map(|(key, _)| key.0)
    }

    pub fn checking(&mut self, key: (u64, u64, usize)) {
        self.pending = Some((key, self.name.value().to_owned()));
    }

    pub fn accept_check(&mut self, key: (u64, u64, usize), path: &Path) -> bool {
        self.filename().and_then(Path::file_name) == path.file_name()
            && self
                .pending
                .take_if(|(pending, _)| *pending == key)
                .is_some()
    }

    pub fn filename(&self) -> Option<&Path> {
        let path = Path::new(
            self.native_name
                .as_deref()
                .unwrap_or_else(|| OsStr::new(self.name.value())),
        );
        is_single_component(path.as_os_str()).then_some(path)
    }

    pub fn confirm_replacement(&mut self, path: PathBuf) {
        self.replace = Some(path);
        self.dialog.focus_on(Decision::Cancel);
        self.reset_footer();
    }

    pub fn reset_footer(&self) {
        self.footer.set(Rect::default());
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

impl super::App {
    pub(in crate::app) fn cancel_save_check(&mut self) {
        if let Some(token) = self
            .picker
            .as_mut()
            .and_then(super::Picker::cancel_save_check)
        {
            self.lanes.cancel(token);
        }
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
}
