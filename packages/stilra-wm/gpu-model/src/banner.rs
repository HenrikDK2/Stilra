//! The texture holding the config-error and notice banner.

use std::io::Result;
use stilra_sys_vulkan_canvas::{Format, Uploads};
use wm_core_api::layout::Rect;
use wm_gpu::area;
use wm_view_model::overlay::Banner;

/// Texture id of the banner; below the cursor sprite, above surface ids.
pub const TEXTURE: u32 = u32::MAX - 6;

#[derive(Default)]
pub struct Texture {
    /// Banner generation the texture holds.
    uploaded: Option<u64>,
}

impl Texture {
    /// Uploads `banner`, the one shown on this output, when the texture does not hold it.
    #[inline]
    pub fn upload(&mut self, banner: Option<&Banner>, uploads: &mut Uploads<'_>) -> Result<()> {
        let Some(banner) = banner else {
            self.uploaded = None;

            return Ok(());
        };

        let rect = banner.rect;
        let fresh = uploads.texture_as(
            TEXTURE,
            rect.w as u32,
            rect.h as u32,
            !banner.is_opaque(),
            Format::AR24,
        )?;

        if fresh || self.uploaded != Some(banner.generation()) {
            let bounds = Rect::new(0, 0, rect.w, rect.h);
            uploads.write(TEXTURE, area(bounds), banner.bytes(), &[])?;
            self.uploaded = Some(banner.generation());
        }

        Ok(())
    }
}
