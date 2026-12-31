//! The grid of one blur and a blurred backdrop on it.

use crate::blur_kernel::GridKernel;
use std::io::{Error, Result};
use stilra_sys_vulkan_frame::canvas::Area;
use stilra_sys_vulkan_resources::effect_pool::EffectImages;
use stilra_sys_vulkan_resources::layers::EffectImage;

/// Blur grid and frost of one effect; the grid follows the wm's effects/blur.rs.
#[derive(Clone, Copy)]
pub struct BlurSpec {
    /// Output pixels per grid cell.
    pub scale: i32,
    /// Gaussian sigma in cells.
    pub sigma: f32,
    /// Kernel half-width in cells.
    pub reach: i32,
    /// Frost strength in percent.
    pub frost: u8,
    /// Average all sixteen pixels at scale four and allow fused compositing.
    pub smooth: bool,
}

impl BlurSpec {
    /// First and last grid cell that reconstructing output `area` reads.
    pub fn cells(&self, area: Area) -> ([i32; 2], [i32; 2]) {
        let scale = self.scale;
        let first = [area.x.div_euclid(scale), area.y.div_euclid(scale)];
        let last = [
            (area.x + area.width as i32 - 1).div_euclid(scale) + 1,
            (area.y + area.height as i32 - 1).div_euclid(scale) + 1,
        ];

        (first, last)
    }

    #[inline]
    pub fn kernel(self) -> GridKernel {
        GridKernel {
            scale: self.scale,
            sigma_bits: self.sigma.to_bits(),
            reach: self.reach,
            smooth: self.scale == 4 && self.smooth,
        }
    }

    #[inline]
    pub fn valid(&self, area: Area) -> bool {
        self.scale >= 1 && self.reach >= 0 && area.width != 0 && area.height != 0
    }
}

/// Where blurred grid cells live.
#[derive(Clone, Copy)]
pub enum Cells {
    /// A pool image of this frame.
    Pool(usize),
    /// A cache kept across frames.
    Cache(u32),
}

/// Blurred backdrop for one output area, drawn by `Paint::blurred`. Valid
/// for the frame that produced it.
#[derive(Clone, Copy)]
pub struct Blurred {
    pub(crate) source: Cells,
    /// Grid cell of image texel (0, 0).
    pub(crate) cells: [i32; 2],
    pub(crate) size: [i32; 2],
    pub(crate) spec: BlurSpec,
    /// The pool's stamp of the frame that made a `Cells::Pool` image.
    pub(crate) frame: u64,
}

impl Blurred {
    /// The pool image `index` of this blur. Fails for a blur of another frame.
    #[inline]
    pub(crate) fn pool<'a>(
        &self,
        effects: &'a EffectImages,
        index: usize,
    ) -> Result<&'a EffectImage> {
        let [width, height] = self.size.map(|cells| cells as u32);

        effects
            .current(index, self.frame, width, height)
            .ok_or_else(|| Error::other("blur of another frame"))
    }
}

impl Blurred {
    #[inline]
    pub fn source(&self) -> Cells {
        self.source
    }

    #[inline]
    pub fn cells(&self) -> [i32; 2] {
        self.cells
    }

    #[inline]
    pub fn size(&self) -> [i32; 2] {
        self.size
    }

    #[inline]
    pub fn spec(&self) -> BlurSpec {
        self.spec
    }
}
