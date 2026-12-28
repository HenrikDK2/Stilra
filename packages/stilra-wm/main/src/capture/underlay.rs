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

const BYTES_PER_PIXEL: usize = 4;

/// Marker for capture underlay state: Vulkan readback already carries the
/// underlay in `frame`, and CPU copies fill zeroed pixels on the fly without
/// retaining a full-screen 33 MiB buffer.
#[derive(Default)]
pub(crate) struct Underlay;

impl Capture {}

/// What captures draw over a copy of `frame`; `None` without exclusions. A
/// Vulkan (`gpu`) readback in `frame` already holds the underlay (render/gpu/underlay.rs).
pub(crate) fn overlay<'a>(
    exclude: &'a Exclusions,
    (_underlay, gpu): (&'a Underlay, bool),
    frame: &'a [u8],
    width: i32,
    mask: [u8; 4],
) -> Option<Overlay<'a>> {
    if !exclude.has_overlay() {
        return None;
    }

    Some(Overlay {
        restored: &exclude.layout.restored,
        covered: &exclude.layout.covered,
        mask,
        underlay: if gpu { frame } else { &[] },
        frame,
        stride: width as usize * BYTES_PER_PIXEL,
    })
}

impl State {
    /// Before drawing: refresh excluded content while a capture reads the
    /// output, so this compose saves what hidden content covers.
    pub(crate) fn prepare_capture(&mut self) {
        if !self.capture.reads_frame() {
            if !self.capture.exclude.is_empty() {
                self.capture.exclude.clear();
            }

            return;
        }

        let scene = Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            banner: self.overlays.banner.as_ref().map(|banner| banner.rect),
            overview: self
                .render
                .anim
                .overview
                .coverage(&self.outputs, self.session.lock.locked()),
            has_ghosts: !self.render.anim.ghosts.is_empty(),
            bounds: self.bounds(),
            background: self.desktop_pixel(),
        };

        if self.capture.exclude.update(&scene, &mut self.dirty) {
            self.capture.invalidate_frame();
            for stream in &mut self.capture.streams {
                if stream.window.is_none()
                    && let Some(copy) = &mut stream.copying
                {
                    copy.masked = true;
                }
            }

            for session in &mut self.capture.sessions {
                if session.window.is_none()
                    && let Some(copy) = &mut session.copying
                {
                    copy.masked = true;
                }
            }
        }
    }
}
