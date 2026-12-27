//! Window border colors from the shared theme.

use stilra_config::Theme;

/// Straight (non-premultiplied) RGBA border colors of focused and unfocused windows.
///
/// ```text
/// use wm_settings::config::Outline;
///
/// let outline = Outline::default();
/// assert_eq!(outline.active, [0xf5, 0xa5, 0x24, 0xff]);
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Outline {
    pub active: [u8; 4],
    pub inactive: [u8; 4],
}

impl Default for Outline {
    fn default() -> Self {
        Self::from(&Theme::default())
    }
}

impl From<&Theme> for Outline {
    fn from(theme: &Theme) -> Self {
        Self {
            active: theme.outline_active.to_u32().to_be_bytes(),
            inactive: theme.outline_inactive.to_u32().to_be_bytes(),
        }
    }
}
