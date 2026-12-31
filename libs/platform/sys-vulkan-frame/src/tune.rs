use super::Area;
use stilra_sys_vulkan_pipelines::shaders::Color;

/// What a light pass draws for SDR outputs after its code pass and the capture copy.
#[derive(Default)]
pub struct Tune {
    /// The tuning LUT and transform, reading the scene image.
    pub pass: Option<(u32, Color)>,
    /// Damage rects shaded by `pass`; storage is reused across frames.
    pub damage: Vec<Area>,
    /// Display-only fills blended over the target (a veil captures must not show).
    pub shade: Vec<(Area, [f32; 4])>,
}

impl Tune {
    #[inline]
    pub fn clear(&mut self) {
        self.pass = None;
        self.damage.clear();
        self.shade.clear();
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.pass.is_some() || !self.shade.is_empty()
    }
}
