use super::{Area, shaders};

/// Samples a ten-bit source the way CPU resampling does.
pub trait SteppedColor: Sized {
    /// Shows the whole source scaled to `area` of the frame, each pixel taking the texel
    /// that CPU resampling picks for ten-bit images (`texel.glsl`), without filtering.
    fn stepped(self, area: Area) -> Self;
}

impl SteppedColor for shaders::Color {
    fn stepped(mut self, area: Area) -> Self {
        // Whole numbers of this size are exact in f32. DISPLAY, the only shader that gives
        // these lanes another meaning, never takes a scaled source.
        self.rows[0][3] = area.width as f32;
        self.rows[1][3] = area.height as f32;
        self.rows[2][3] = area.x as f32;
        self.dst[3] = area.y as f32;
        self
    }
}
