//! Textures shared by the Vulkan SDR tuning and HDR encode passes.

use std::{rc::Rc, sync::Arc};
use stilra_color::IccGrid;

pub const SDR_LUT: u32 = u32::MAX;
pub const HDR_LUT: u32 = u32::MAX - 7;

/// What the shared LUT textures hold. The compositor uploads them: built here,
/// the nothing-changed upload measured twice as slow.
#[derive(Default)]
pub struct Textures {
    pub response: Option<Rc<[u8; 1024]>>,
    pub sdr: Option<Arc<IccGrid>>,
    pub hdr: Option<Arc<IccGrid>>,
}
