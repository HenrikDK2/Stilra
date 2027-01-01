//! Toplevel capture source: one window's surface tree, live while covered or hidden.
//!
//! Damage comes from the tree's commits, not from composed output damage, and the
//! frame is composited from surface pixels after the display frame was handed to
//! the backend. The display indicator is independent of the window copy.
//! Behavior: `docs/usage/capture.md` `# Screen sharing`
//! and `docs/usage/display.md` `# Presentation feedback`.

mod composite;
mod hidden;
mod intake;
mod tree;

mod direct;

use super::damage::FrameDamage;
use crate::state::PixelStorage;

pub(crate) use intake::WindowCaptures;
pub(super) use composite::Image;
use composite::{Canvas, single_image};
use tree::Members;
use wm_core::layout::Rect;
pub(crate) use wm_capture_model::window::Window;

const BYTES_PER_PIXEL: usize = 4;

pub(in crate::capture) fn find(
    surfaces: &[crate::state::Surface],
    (surface, generation): (u32, u64),
) -> Option<usize> {
    surfaces
        .iter()
        .position(|s| s.id == surface && s.map_generation == generation && s.mapped)
}

pub(in crate::capture) fn buffer_bounds(surface: &crate::state::Surface) -> Rect {
    Rect::new(0, 0, surface.image.w.max(1), surface.image.h.max(1))
}

pub(super) struct Tree {
    members: Members,
    pub(super) changed: bool,
}

impl Tree {
    /// Only wait for a live member with an in-flight copy of GPU-only content.
    pub(super) fn readback_pending(&self, surfaces: &[crate::state::Surface]) -> bool {
        self.members
            .as_slice()
            .iter()
            .any(|member| surfaces[member.index].dma.restoring())
    }
}

/// Compositing a window capture from its surface tree.
pub(super) trait ComposeWindow {
    fn members(&mut self, surfaces: &[crate::state::Surface], root: usize) -> Tree;
    fn prepare(
        &mut self,
        surfaces: &[crate::state::Surface],
        tree: &Tree,
        root: usize,
        masked: bool,
    ) -> Image;
    fn shows(&self, toplevel: &crate::state::Surface) -> bool;
}

impl ComposeWindow for Window {
    fn members(&mut self, surfaces: &[crate::state::Surface], root: usize) -> Tree {
        let members = Members::list(surfaces, root);
        let layout = members.layout(surfaces);
        let changed = layout != self.layout;

        if changed {
            self.layout = layout;
            self.fresh.add(self.bounds);
        }

        Tree { members, changed }
    }

    fn prepare(
        &mut self,
        surfaces: &[crate::state::Surface],
        tree: &Tree,
        root: usize,
        masked: bool,
    ) -> Image {
        let image = single_image(&surfaces[root], tree.members.as_slice().len());

        if !matches!(image, Image::Staging) {
            self.staged = false;
        } else if !masked && (!self.staged || !self.fresh.is_empty()) {
            composite(self, surfaces, &tree.members);
        }

        image
    }

    fn shows(&self, toplevel: &crate::state::Surface) -> bool {
        toplevel.id == self.surface && toplevel.map_generation == self.generation
    }
}


/// Bring `staging` up to date over `fresh`; the first pass paints the whole window.
fn composite(window: &mut Window, surfaces: &[crate::state::Surface], members: &Members) {
    let bytes = window.bounds.w as usize * window.bounds.h as usize * BYTES_PER_PIXEL;

    // Sized once per window size; steady-state frames reuse it.
    if window.staging.len() != bytes {
        window.staging = PixelStorage::new(bytes);
        window.staged = false;
    }

    if !window.staged {
        window.fresh = FrameDamage::full(window.bounds);
        window.staged = true;
    }

    let mut canvas = Canvas {
        pixels: &mut window.staging,
        width: window.bounds.w,
    };

    composite::composite(
        &mut canvas,
        window.fresh.rects(),
        surfaces,
        members.as_slice(),
    );
    window.fresh.clear();
}
