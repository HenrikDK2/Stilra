use stilra_app::ui::TextEdit;

use super::Operations;

impl Operations {
    pub(in super::super) fn text_edit(&mut self) -> Option<&mut TextEdit> {
        if let Some(edit) = &mut self.compress {
            return edit.text_edit();
        }

        if self.archive.editing() {
            return self.archive.text_edit();
        }

        if self.sheet {
            return None;
        }

        self.name.as_mut().map(|name| &mut name.edit)
    }

    pub(in super::super) fn captures_text_keys(&self) -> bool {
        self.compress.is_some() || self.archive.editing() || self.name.is_some() || self.sheet
    }
}
