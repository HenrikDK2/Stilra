//! Window border colors shared by the `window` block and `app` blocks.

use super::app::{App, Window};

/// Straight (non-premultiplied) RGBA border colors of focused and unfocused windows.
///
/// ```
/// use wm_core::config::Outline;
///
/// let outline = Outline::default().resolve(&[], Some("foot"));
/// assert_eq!(outline.active, [0x44, 0xa4, 0xda, 0xff]);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Outline {
    pub active: [u8; 4],
    pub inactive: [u8; 4],
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            active: [0x44, 0xa4, 0xda, 0xff],
            inactive: [0x36, 0x3e, 0x44, 0xff],
        }
    }
}

impl Outline {
    /// Applies every app rule matching `id` in configuration order; later rules win.
    pub fn resolve<'a>(mut self, apps: &[App], window: impl Into<Window<'a>>) -> Self {
        let window = window.into();

        for app in apps.iter().filter(|app| window.matches(&app.pattern)) {
            app.outline.apply(&mut self);
        }

        self
    }
}

/// Border colors set by one block; `None` keeps the value underneath.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct OutlineOverrides {
    pub active: Option<[u8; 4]>,
    pub inactive: Option<[u8; 4]>,
}

impl OutlineOverrides {
    pub fn apply(&self, outline: &mut Outline) {
        outline.active = self.active.unwrap_or(outline.active);
        outline.inactive = self.inactive.unwrap_or(outline.inactive);
    }
}
