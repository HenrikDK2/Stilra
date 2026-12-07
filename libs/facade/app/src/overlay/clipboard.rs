use super::Overlay;
use crate::text_field::{Clipboard, ClipboardClient, Paste};

impl ClipboardClient for Overlay {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard> {
        self.clipboard.as_mut()
    }

    fn text_paste(&mut self, paste: Paste) {
        self.pasted = Some(paste);
    }
}
