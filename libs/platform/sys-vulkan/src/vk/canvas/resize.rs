use super::{Area, Canvas, EffectImages, OutputTarget, Result};

impl Canvas {
    /// Shows `area` of the desktop from now on. Another size replaces the images, scanout
    /// ones too: returns true, and the next frame repaints all of them. Call after the last
    /// submission signals its completion fd to avoid waiting on the rendering thread.
    /// Imported textures and upload storage remain valid.
    pub fn show(&mut self, area: Area) -> Result<bool> {
        self.origin = (area.x, area.y);
        let extent = self.target.extent;

        if (area.width, area.height) == (extent.width, extent.height) {
            return Ok(false);
        }

        self.completed()?;
        self.target = OutputTarget::new(self.target.graphics.clone(), area.width, area.height)?;
        self.chain.clear();
        self.pq_chain.clear();
        self.current = 0;
        self.effects = EffectImages::default();
        self.hdr = None;
        self.sdr = None;
        self.capture.release();
        self.drop_mirror();

        Ok(true)
    }
}
