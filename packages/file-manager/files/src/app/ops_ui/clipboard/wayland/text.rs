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
    pub(in crate::app) fn text_clipboard_key(&mut self, event: KeyEvent) -> bool {
        let (mods, symbol) = Binding::event(event).parts();

        if mods != stilra_app::keymap::CTRL {
            return false;
        }

        let editing_path = self.pathbar.edit.is_some();
        let Some(edit) = self.pathbar.edit.as_mut().or(self.filter.query.as_mut()) else {
            return false;
        };

        let Some(clipboard) = &mut self.wayland_clipboard else {
            return false;
        };

        let cut = char::from_u32(symbol) == Some('x');

        match char::from_u32(symbol) {
            Some('c' | 'x') => {
                let selected = edit.selected_text();

                if selected.is_empty() {
                    return true;
                }

                let data = Payload::Text(Arc::from(selected.as_bytes()));
                let source = clipboard
                    .manager
                    .create_data_source(&self.window.shell.queue, data);

                for mime in Mime::ALL {
                    source.offer(mime.name().into());
                }

                clipboard
                    .device
                    .set_selection(Some(&source), self.seat.serial());
                clipboard.owner = Some(source);
                clipboard.publishing = true;
                let cancel_file_cut = std::mem::take(&mut clipboard.cut);

                if cut {
                    edit.replace("");
                    edit.restart_caret(stilra_app::wl::monotonic_ns());
                    self.path_text_changed(editing_path);
                }

                if cancel_file_cut {
                    self.clipboard_request(Request::CancelCut);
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
            _ => return false,
        }

        true
    }

    pub(super) fn finish_text_paste(&mut self, token: u64, data: io::Result<Vec<u8>>) {
        let editing_path = self.pathbar.edit.is_some();

        if self.input.keyboard_active
            && let Ok(text) = data.map(String::from_utf8)
            && let Ok(text) = text
            && let Some(edit) = self.pathbar.edit.as_mut().or(self.filter.query.as_mut())
            && edit.finish_paste(token, text)
        {
            edit.restart_caret(stilra_app::wl::monotonic_ns());
            self.path_text_changed(editing_path);
        }
    }
}
