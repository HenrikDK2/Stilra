use stilra_app::{
    keymap::Binding,
    text_field::{ClipboardCommand, Paste, TextMime},
    wl::KeyEvent,
};

use super::*;

impl App {
    pub(in crate::app) fn copy_clipboard_text(&mut self, value: &str) {
        let Some(clipboard) = &mut self.wayland_clipboard else {
            return;
        };

        let source = clipboard.manager.create_data_source(
            &self.window.shell.queue,
            Payload::Text(Arc::from(value.as_bytes())),
        );

        for mime in TextMime::ALL {
            source.offer(mime.name().into());
        }

        clipboard
            .device
            .set_selection(Some(&source), self.seat.serial());
        clipboard.owner = Some(source);
        clipboard.publishing = true;

        if std::mem::take(&mut clipboard.cut) {
            self.clipboard_request(Request::CancelCut);
        }
    }

    pub(in crate::app) fn text_clipboard_key(&mut self, event: KeyEvent) -> bool {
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

                if !selected.is_empty() {
                    let data = Payload::Text(Arc::from(selected.as_bytes()));
                    let source = clipboard.manager.create_data_source(&queue, data);

                    for mime in TextMime::ALL {
                        source.offer(mime.name().into());
                    }

                    clipboard.device.set_selection(Some(&source), serial);
                    clipboard.owner = Some(source);
                    clipboard.publishing = true;
                    cancel_file_cut = std::mem::take(&mut clipboard.cut);

                    if command == ClipboardCommand::Cut {
                        edit.replace("");
                        edit.restart_caret(stilra_app::wl::monotonic_ns());
                        changed = true;
                    }
                }
            }
            ClipboardCommand::Paste => {
                if let Some((offer, mime)) = clipboard
                    .selection
                    .as_ref()
                    .and_then(|offer| Some((offer, events::text_mime(offer)?)))
                    && let Ok(fd) = clipboard
                        .transfers
                        .receive(Incoming::Text(edit.begin_paste()))
                {
                    offer.receive(mime.name().into(), fd.as_fd());
                }
            }
        }

        self.wayland_clipboard = Some(clipboard);

        if changed {
            self.text_edit_changed(target);
        }

        if cancel_file_cut {
            self.clipboard_request(Request::CancelCut);
        }

        true
    }

    pub(super) fn finish_text_paste(&mut self, token: u64, data: io::Result<Vec<u8>>) {
        if self.seat.keyboard_focus().is_some()
            && let Ok(bytes) = data
            && let Some((target, edit)) = self.focused_text_edit()
            && Paste::new(token, bytes).apply(edit)
        {
            self.text_edit_changed(target);
        }
    }
}
