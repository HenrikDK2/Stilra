use stilra_app::{
    keymap::Binding,
    text_field::{ClipboardCommand, Paste, offer_text},
    wl::KeyEvent,
};

use super::*;

fn copy_text(
    clipboard: &mut WaylandClipboard,
    queue: &QueueHandle<App>,
    serial: u32,
    value: &str,
) -> bool {
    let Some(source) = offer_text(
        &clipboard.manager,
        &clipboard.device,
        queue,
        serial,
        value,
        Payload::Text,
    ) else {
        return false;
    };

    clipboard.owner = Some(source);
    clipboard.publishing = true;
    true
}

use super::super::ClipboardImpl;

pub(in crate::app) trait TextClipboardImpl {
    fn copy_clipboard_text(&mut self, value: &str) -> bool;
    fn text_clipboard_key(&mut self, event: KeyEvent) -> bool;
    fn finish_text_paste(&mut self, token: u64, data: io::Result<Vec<u8>>);
}

impl TextClipboardImpl for files_app_state::App<App> {
    fn copy_clipboard_text(&mut self, value: &str) -> bool {
        let Some(clipboard) = &mut self.wayland_clipboard else {
            return false;
        };

        if !copy_text(
            clipboard,
            &self.window.shell.queue,
            self.seat.serial(),
            value,
        ) {
            return false;
        }
        if std::mem::take(&mut clipboard.cut) {
            self.clipboard_request(Request::CancelCut);
        }
        true
    }

    fn text_clipboard_key(&mut self, event: KeyEvent) -> bool {
        let (_, symbol) = Binding::event(event).parts();
        let Some(command) = ClipboardCommand::for_key(symbol, event.mods) else {
            return false;
        };

        let queue = self.window.shell.queue.clone();
        let serial = self.seat.serial();
        let Some(mut clipboard) = self.wayland_clipboard.take() else {
            return false;
        };

        let Some((target, edit)) = self.focused_text_edit() else {
            self.wayland_clipboard = Some(clipboard);
            return false;
        };

        let mut changed = false;
        let mut cancel_file_cut = false;

        match command {
            ClipboardCommand::Copy | ClipboardCommand::Cut => {
                let selected = edit.selected_text();

                if copy_text(&mut clipboard, &queue, serial, selected) {
                    cancel_file_cut = std::mem::take(&mut clipboard.cut);

                    if command == ClipboardCommand::Cut {
                        edit.replace("");
                        edit.restart_caret(stilra_app::wl::monotonic_ns());
                        changed = true;
                    }
                }
            }
            ClipboardCommand::Paste => {
                const TEXT_PASTE_LIMIT: usize = 64 * 1024;
                if let Some((offer, mime)) = clipboard
                    .selection
                    .as_ref()
                    .and_then(|offer| Some((offer, events::text_mime(offer)?)))
                    && let Ok(fd) = clipboard
                        .transfers
                        .receive_limited(Incoming::Text(edit.begin_paste()), TEXT_PASTE_LIMIT)
                {
                    offer.receive(mime.name().into(), fd.as_fd());
                }
            }
        }

        self.wayland_clipboard = Some(clipboard);

        if changed {
            if let Some(edit) = &mut self.ops.compress {
                edit.refresh(self.search.folder_entries(&self.list.entries));
            }
            self.text_edit_changed(target);
        }

        if cancel_file_cut {
            self.clipboard_request(Request::CancelCut);
        }

        true
    }

    fn finish_text_paste(&mut self, token: u64, data: io::Result<Vec<u8>>) {
        if self.seat.keyboard_focus().is_some()
            && let Ok(bytes) = data
            && let Some((target, edit)) = self.focused_text_edit()
            && Paste::new(token, bytes).apply(edit)
        {
            if let Some(edit) = &mut self.ops.compress {
                edit.refresh(self.search.folder_entries(&self.list.entries));
            }
            self.text_edit_changed(target);
        }
    }
}
