//! The desktop fill pixel.

impl crate::state::State {
    pub(crate) fn desktop_pixel(&self) -> [u8; 4] {
        let [blue, green, red, _] = self
            .style
            .theme
            .desktop_background
            .premultiplied_argb()
            .to_le_bytes();
        [blue, green, red, 255]
    }
}
