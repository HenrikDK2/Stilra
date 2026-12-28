use super::{Area, Canvas, EffectImages, Error, Extent2D, OutputTarget, Result};

pub(in super::super) fn validate_extent(width: u32, height: u32) -> Result<Extent2D> {
    if width == 0 || height == 0 {
        return Err(Error::other("empty output target"));
    }

    Ok(Extent2D { width, height })
}

impl Canvas {
    /// Allocates the private BGRA8 output attachment on first SDR use.
    pub(in super::super) fn ensure_target(&mut self) -> Result<()> {
        if self.target.is_none() {
            let Extent2D { width, height } = self.extent;
            self.target = Some(OutputTarget::new(self.graphics.clone(), width, height)?);
        }

        Ok(())
    }

    /// Shows `area` of the desktop from now on. Another size replaces the images, scanout
    /// ones too: returns true, and the next frame repaints all of them. Call after the last
    /// submission signals its completion fd to avoid waiting on the rendering thread.
    /// Imported textures and upload storage remain valid.
    pub fn show(&mut self, area: Area) -> Result<bool> {
        self.origin = (area.x, area.y);

        if (area.width, area.height) == (self.extent.width, self.extent.height) {
            return Ok(false);
        }

        let extent = validate_extent(area.width, area.height)?;

        self.completed()?;
        self.extent = extent;
        self.target = None;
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
