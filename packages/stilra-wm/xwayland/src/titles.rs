//! WM_NAME and _NET_WM_NAME of an X11 window; the UTF-8 name wins.

use stilra_x11::wm::Metadata;

use crate::XwmHost;

#[derive(Default)]
pub struct XTitles {
    utf8: Option<String>,
    legacy: Option<String>,
}

impl XTitles {
    pub fn current(&self) -> &str {
        self.utf8
            .as_deref()
            .or(self.legacy.as_deref())
            .unwrap_or_default()
    }

    pub fn update(
        &mut self,
        modern: bool,
        value: Option<Metadata<'_>>,
        host: &mut impl XwmHost,
        window: u32,
    ) {
        let title = match value {
            Some(Metadata::Title { bytes, encoding }) => {
                let bytes = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
                let bytes = wm_core_api::text::clamp_bytes(bytes);
                // X11 STRING (atom 31) uses Latin-1. _NET_WM_NAME uses UTF-8.
                Some(if encoding == 31 {
                    bytes.iter().copied().map(char::from).collect()
                } else {
                    String::from_utf8_lossy(bytes).into_owned()
                })
            }
            _ => None,
        };

        if modern {
            self.utf8 = title;
        } else {
            self.legacy = title;
        }

        host.title_changed(window, wm_core_api::text::clamp(self.current()));
    }
}
