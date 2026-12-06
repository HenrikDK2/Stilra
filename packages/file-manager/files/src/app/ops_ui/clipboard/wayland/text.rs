use stilra_app::{keymap::Binding, wl::KeyEvent};

use super::*;

/// Preference order for plain text offers, with explicit UTF-8 first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Mime {
    Plain,
    LegacyUtf8,
    Utf8,
}

impl Mime {
    const ALL: [Self; 3] = [Self::Utf8, Self::LegacyUtf8, Self::Plain];

    pub(super) fn parse(mime: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|offered| offered.name() == mime)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Plain => "text/plain",
            Self::LegacyUtf8 => "UTF8_STRING",
            Self::Utf8 => "text/plain;charset=utf-8",
        }
    }
}

impl App {
    pub(in crate::app) fn copy_clipboard_text(&mut self, value: &str) {
        let Some(clipboard) = &mut self.wayland_clipboard else {
            return;
        };

        let source = clipboard.manager.create_data_source(
            &self.window.shell.queue,
            Payload::Text(Arc::from(value.as_bytes())),
        );

        for mime in Mime::ALL {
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
        let (mods, symbol) = Binding::event(event).parts();

        let command = char::from_u32(symbol);

        if mods != stilra_app::keymap::CTRL || !matches!(command, Some('c' | 'x' | 'v')) {
            return false;
        }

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
            Some('c' | 'x') => {
                let selected = edit.selected_text();

                if !selected.is_empty() {
                    let data = Payload::Text(Arc::from(selected.as_bytes()));
                    let source = clipboard.manager.create_data_source(&queue, data);

                    for mime in Mime::ALL {
                        source.offer(mime.name().into());
                    }

                    clipboard.device.set_selection(Some(&source), serial);
                    clipboard.owner = Some(source);
                    clipboard.publishing = true;
                    cancel_file_cut = std::mem::take(&mut clipboard.cut);

                    if command == Some('x') {
                        edit.replace("");
                        edit.restart_caret(stilra_app::wl::monotonic_ns());
                        changed = true;
                    }
                }
            }
            Some('v') => {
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
            _ => unreachable!(),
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
            && let Ok(text) = data.map(String::from_utf8)
            && let Ok(text) = text
            && let Some((target, edit)) = self.focused_text_edit()
            && edit.finish_paste(token, text)
        {
            edit.restart_caret(stilra_app::wl::monotonic_ns());
            self.text_edit_changed(target);
        }
    }
}
