//! Underlay save: the composed pixels under hidden content, kept so captures
//! can restore them (`exclude.rs` decides what is hidden).
//!
//! Compose draws bottom to top. Just before it draws hidden content into a
//! damaged area, it saves that area's pixels here; the capture copy patches
//! them back. Only damaged areas are saved: undamaged pixels underneath did
//! not change since their last save, and layout changes damage every
//! affected rectangle.

use super::exclude::Scene;
use crate::{
    capture::ApplyExclusions as _, render::fill::FillState as _, state::access::AccessState as _,
};

use crate::state::State;
pub(crate) use wm_capture_model::underlay::overlay;

pub(crate) trait UnderlayState {
    /// Before drawing: refresh excluded content while a capture reads the
    /// output, so this compose saves what hidden content covers.
    fn prepare_capture(&mut self);
}

impl UnderlayState for State {
    #[inline]
    fn prepare_capture(&mut self) {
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
