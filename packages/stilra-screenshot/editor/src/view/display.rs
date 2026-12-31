//! The buffers and state of one output.

use stilra_app::OutputModel;
use stilra_ui::Rect;

use crate::paint;

#[derive(Default)]
pub(crate) struct Display {
    pub bounds: Rect,
    pub scale: stilra_ui::Scale,
    pub revision: u64,
    pub dirty: bool,
    pub animated: bool,
    pub transparent: bool,
    pub pixels: Vec<u32>,
    pub previous: Vec<u32>,
    /// What `previous` shows, when the next frame can be repainted from it.
    pub shown: Option<paint::Shown>,
    pub scratch: Vec<u32>,
    pub blur_scratch: Vec<u32>,
}

impl OutputModel for Display {
    type History = stilra_wlclient::SurfaceDamage;

    fn reset(&mut self) {
        self.revision = 0;
        self.transparent = false;
        self.dirty = true;
        self.animated = false;
        self.previous.clear();
        self.shown = None;
        self.scratch.clear();
        self.blur_scratch.clear();
    }
}
