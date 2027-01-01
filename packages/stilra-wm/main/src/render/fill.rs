//! The desktop fill pixel.

/// Fill behaviour of the compositor.
pub(crate) trait FillState {
    fn desktop_pixel(&self) -> [u8; 4];
}

impl FillState for crate::state::State {
    fn desktop_pixel(&self) -> [u8; 4] {
        let [blue, green, red, _] = self
            .style
            .theme
            .desktop_background
            .premultiplied_argb()
            .to_le_bytes();
        [blue, green, red, 255]
    }
}
