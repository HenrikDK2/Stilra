//! Compositing a window capture from its surface tree.

use crate::{
    composite::{self, Canvas, Image, single_image},
    tree::Members,
};
use wm_capture::damage::FrameDamage;
use wm_capture_model::window::Window;
use wm_core_api::pixels::PixelStorage;
use wm_state::{Surface, SurfaceIndex};

const BYTES_PER_PIXEL: usize = 4;

pub struct Tree {
    members: Members,
    pub changed: bool,
}

impl Tree {
    /// Only wait for a live member with an in-flight copy of GPU-only content.
    pub fn readback_pending(&self, surfaces: &[Surface]) -> bool {
        self.members
            .as_slice()
            .iter()
            .any(|member| surfaces[member.index].dma.restoring())
    }
}

/// Compositing a window capture from its surface tree.
pub trait ComposeWindow {
    fn members(&mut self, surfaces: &[Surface], root: usize, parents: &mut SurfaceIndex) -> Tree;
    fn prepare(&mut self, surfaces: &[Surface], tree: &Tree, root: usize, masked: bool) -> Image;
}

impl ComposeWindow for Window {
    fn members(&mut self, surfaces: &[Surface], root: usize, parents: &mut SurfaceIndex) -> Tree {
        let members = Members::list(surfaces, root, parents);
        let layout = members.layout(surfaces);
        let changed = layout != self.layout;

        if changed {
            self.layout = layout;
            self.fresh.add(self.bounds);
        }

        Tree { members, changed }
    }

    fn prepare(&mut self, surfaces: &[Surface], tree: &Tree, root: usize, masked: bool) -> Image {
        let image = single_image(&surfaces[root], tree.members.as_slice().len());

        if !matches!(image, Image::Staging) {
            self.staged = false;
        } else if !masked && (!self.staged || !self.fresh.is_empty()) {
            composite(self, surfaces, &tree.members);
        }

        image
    }
}

/// Bring `staging` up to date over `fresh`; the first pass paints the whole window.
fn composite(window: &mut Window, surfaces: &[Surface], members: &Members) {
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
