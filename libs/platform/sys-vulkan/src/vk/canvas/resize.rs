use super::{Canvas, EffectImages, OutputTarget, Result};

impl Canvas {
    /// Resize an off-screen output. Call after the last submission signals
    /// its completion fd to avoid waiting on the rendering thread.
    /// Imported textures and upload storage remain valid across size changes.
    pub fn resize_offscreen(&mut self, width: u32, height: u32) -> Result<bool> {
        let extent = self.target.extent;

        if !self.chain.is_empty() || (width, height) == (extent.width, extent.height) {
            return Ok(false);
        }

        self.completed()?;
        self.target = OutputTarget::new(self.target.graphics.clone(), width, height)?;
        self.effects = EffectImages::default();
        self.hdr = None;
        self.sdr = None;
        self.capture = None;
        self.capture_codes = None;
        self.capture_ready = false;
        self.capture_codes_area = None;

        Ok(true)
    }
}
