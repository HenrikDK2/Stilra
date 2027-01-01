//! What the GPU overview keeps between frames.
use stilra_sys_vulkan_canvas::Uploads;
use wm_core_api::{layout::Rect, workspace::WORKSPACES};

/// While only the feedback of its cards changes, or how far it is open, the desktop
/// below is the picture of the frame before.
#[derive(Default)]
pub struct Overview {
    /// Generation of the uploaded chrome.
    pub chrome: u64,
    pub kept: Option<Kept>,
    pub previews: Option<PreviewLayout>,
}

pub type PreviewLayout = [Option<(usize, Rect)>; WORKSPACES];

/// The kept layers, which the canvas may have freed since.
#[derive(Clone, Copy)]
pub struct Kept {
    pub bounds: Rect,
    /// How far open the blur was made for.
    pub amount: f32,
    pub hdr_params: Option<[u32; 14]>,
}

impl Overview {
    /// Frees the layers this frame does not use for whatever else it draws.
    #[inline]
    pub fn release(&self, uploads: &mut Uploads<'_>) {
        uploads.release_kept(|_| self.kept.is_some());
    }

    /// The frame that wrote the layers was not submitted.
    #[inline]
    pub fn forget(&mut self) {
        self.kept = None;
        self.previews = None;
    }
}
