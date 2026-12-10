//! Underlay save: the composed pixels under hidden content, kept so captures
//! can restore them (`exclude.rs` decides what is hidden).
//!
//! Compose draws bottom to top. Just before it draws hidden content into a
//! damaged area, it saves that area's pixels here; the capture copy patches
//! them back. Only damaged areas are saved: undamaged pixels underneath did
//! not change since their last save, and layout changes damage every
//! affected rectangle.

use super::{
    Capture,
    exclude::{Exclusions, Scene},
    overlay::Overlay,
};

use crate::state::State;
use wm_core::layout::Rect;

const BYTES_PER_PIXEL: usize = 4;

/// Saved pixels, laid out like `State.frame`.
///
/// Allocated at output size while hidden content exists and a capture reads
/// the frame; zeroed allocation commits pages only where saves write.
#[derive(Default)]
pub(crate) struct Underlay {
    pixels: Vec<u8>,
}

impl Underlay {
    fn reserve(&mut self, len: usize) {
        if self.pixels.len() != len {
            self.pixels = vec![0; len];
        }
    }

    fn release(&mut self) {
        self.pixels = Vec::new();
    }

    /// Save `area` of `frame`, or the background when nothing is drawn there yet.
    fn save(&mut self, area: Rect, frame: &[u8], width: i32, background: Option<[u8; 4]>) {
        let stride = width as usize * BYTES_PER_PIXEL;
        let column = area.x as usize * BYTES_PER_PIXEL;
        let span = area.w as usize * BYTES_PER_PIXEL;

        for y in area.y..area.y + area.h {
            let start = y as usize * stride + column;
            let saved = &mut self.pixels[start..start + span];

            if let Some(background) = background {
                saved.as_chunks_mut::<4>().0.fill(background);
            } else {
                saved.copy_from_slice(&frame[start..start + span]);
            }
        }
    }
}

impl Capture {
    /// Called by compose right before it draws surface `id` into `area`.
    ///
    /// When supplied, `background` is the solid color used in place of frame pixels.
    pub(crate) fn stash(
        &mut self,
        id: u32,
        area: Rect,
        frame: &[u8],
        width: i32,
        background: Option<[u8; 4]>,
    ) {
        if self.exclude.layout.restored.is_empty() {
            return;
        }

        for piece in &self.exclude.layout.restored {
            let part = piece.rect.clip(area);

            if piece.id == id && !part.is_empty() {
                self.underlay.save(part, frame, width, background);
            }
        }
    }
}

/// What captures draw over a copy of `frame`; `None` without exclusions. A
/// Vulkan (`gpu`) readback in `frame` already holds the underlay (render/gpu/underlay.rs).
pub(crate) fn overlay<'a>(
    exclude: &'a Exclusions,
    (underlay, gpu): (&'a Underlay, bool),
    frame: &'a [u8],
    width: i32,
    mask: [u8; 4],
) -> Option<Overlay<'a>> {
    if exclude.is_empty() {
        return None;
    }

    Some(Overlay {
        layout: &exclude.layout,
        mask,
        underlay: if gpu { frame } else { &underlay.pixels },
        frame,
        stride: width as usize * BYTES_PER_PIXEL,
    })
}

impl State {
    /// Before drawing: refresh excluded content while a capture reads the
    /// output, so this compose saves what hidden content covers.
    pub(crate) fn prepare_capture(&mut self) {
        if !self.capture.reads_frame() {
            if !self.capture.underlay.pixels.is_empty() || !self.capture.exclude.is_empty() {
                self.capture.exclude.clear();
                self.capture.underlay.release();
            }

            return;
        }

        let scene = Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            banner: self.banner.as_ref().map(|banner| banner.rect),
            bounds: self.bounds(),
            background: self.desktop_pixel(),
        };

        self.capture.exclude.update(&scene, &mut self.dirty);

        // Kept while the capture lasts, so hidden content coming and going does not reallocate.
        if !self.capture.exclude.layout.restored.is_empty() {
            let len = self.w as usize * self.h as usize * BYTES_PER_PIXEL;
            self.capture.underlay.reserve(len);
        }
    }
}
