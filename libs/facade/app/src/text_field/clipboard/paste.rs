use super::{TextEdit, TextStorage};

/// Completed clipboard receive. Bytes are erased when released.
///
/// ```ignore
/// paste.apply(&mut edit);
/// ```
pub struct Paste {
    token: u64,
    bytes: Vec<u8>,
}

impl Paste {
    /// Wrap bytes read for the token returned by `TextEdit::begin_paste`.
    pub fn new(token: u64, bytes: Vec<u8>) -> Self {
        Self { token, bytes }
    }

    pub fn apply(&self, edit: &mut TextEdit<impl TextStorage>) -> bool {
        self.apply_if(edit, |_| true, usize::MAX)
    }

    pub fn apply_if(
        &self,
        edit: &mut TextEdit<impl TextStorage>,
        allows: impl FnOnce(&str) -> bool,
        capacity: usize,
    ) -> bool {
        let Ok(text) = std::str::from_utf8(&self.bytes) else {
            return false;
        };

        let retained = edit.value().len() - edit.selection().len();

        if text.len() > capacity.saturating_sub(retained)
            || !allows(text)
            || !edit.finish_paste_text(self.token, text)
        {
            return false;
        }

        edit.restart_caret(stilra_wlclient::monotonic_ns());
        true
    }
}

impl Drop for Paste {
    fn drop(&mut self) {
        stilra_sys::secret::erase(&mut self.bytes);
    }
}
