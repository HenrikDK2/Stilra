//! A client buffer may back both a committed surface and an outstanding frame.
use super::{State, Surface, image_rect, visibility};
use crate::{handlers::Buffer, trace::Event};
use std::sync::atomic::Ordering;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PresentPath {
    Compose,
    Direct,
    /// A shm frame copied into a KMS dumb buffer.
    DirectCopy,
}

pub(crate) struct DirectPresent(WlBuffer);

impl DirectPresent {
    pub(crate) fn from_resource(buffer: &WlBuffer) -> Option<Self> {
        buffer.data::<Buffer>().map(|_| Self::hold(buffer))
    }

    fn hold(buffer: &WlBuffer) -> Self {
        buffer
            .data::<Buffer>()
            .unwrap()
            .uses
            .fetch_add(1, Ordering::Relaxed);
        Self(buffer.clone())
    }

    pub(crate) fn buffer(&self) -> &Buffer {
        self.0.data::<Buffer>().unwrap()
    }

    pub(crate) fn fault(&self) {
        self.0.post_error(0u32, "unreadable shm buffer");
    }
}

impl Clone for DirectPresent {
    fn clone(&self) -> Self {
        Self::hold(&self.0)
    }
}

impl Drop for DirectPresent {
    fn drop(&mut self) {
        if self.buffer().uses.fetch_sub(1, Ordering::AcqRel) == 1 && self.0.is_alive() {
            self.0.release();
        }
    }
}

impl Surface {
    pub(crate) fn restore_direct(&mut self) {
        let Some(frame) = self.held.take() else {
            return;
        };
        let b = frame.buffer();
        let stride = b.w as usize * 4;
        if !b.map.copy_rows(
            b.offset,
            b.stride,
            &mut self.pixels,
            stride,
            stride,
            b.h as usize,
        ) {
            frame.fault();
        }
        self.solid_rows.fill(None);
    }
}

impl State {
    pub(crate) fn present_path(&self) -> PresentPath {
        self.present_path.unwrap_or(PresentPath::Compose)
    }

    fn top_candidate(&self) -> Option<&Surface> {
        if self.banner.is_some() {
            return None;
        }
        let bounds = self.bounds();
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds,
            pixel_pool: self.pixel_pool.as_ref(),
        };
        let s = scene.ordered().filter(|s| s.rect.is_some()).last()?;

        (s.mapped
            && !s.border
            && (!self.model.floating(s.id) || self.model.fullscreen(s.id))
            && s.effects == Default::default()
            && image_rect(s) == bounds
            && s.buffer_rect() == bounds)
            .then_some(s)
    }

    fn matches_output(&self, surface: &Surface, buffer: &Buffer) -> bool {
        buffer.ten_bit == self.output_color.is_some()
            && *self.surface_color(surface)
                == self
                    .output_color
                    .as_ref()
                    .map(|output| output.description)
                    .unwrap_or_default()
    }

    pub(crate) fn retain_candidate(&self, index: usize) -> bool {
        let s = &self.surfaces[index];
        let Some(b) = s
            .pending
            .as_ref()
            .and_then(Option::as_ref)
            .and_then(|b| b.data::<Buffer>())
        else {
            return false;
        };
        b.w == self.w
            && b.h == self.h
            && (!b.alpha || s.opaque.covers(self.bounds()))
            && self.matches_output(s, b)
            && (!s.mapped || self.top_candidate().is_some_and(|top| top.id == s.id))
            && (self.direct_target)(b) != PresentPath::Compose
    }

    pub(crate) fn prepare_import(
        &mut self,
        index: usize,
        retain: bool,
    ) -> Option<visibility::FrameImage> {
        if retain {
            self.restore_frame_image();
            return None;
        }
        let s = &mut self.surfaces[index];
        if s.pending.is_some() {
            s.restore_direct();
        }
        if self.presented.is_some() || s.held.is_some() {
            None
        } else {
            self.commit_frame_image(index)
        }
    }

    fn direct_surface(&self) -> Option<usize> {
        let s = self.top_candidate()?;
        let b = s.held.as_ref()?.buffer();
        (visibility::opaque_image(s, self.bounds()) && self.matches_output(s, b))
            .then(|| self.surfaces.iter().position(|w| w.id == s.id).unwrap())
    }

    pub(crate) fn prepare_present(&mut self) {
        let candidate = self.direct_surface();
        let path = candidate
            .map(|i| (self.direct_target)(self.surfaces[i].held.as_ref().unwrap().buffer()))
            .unwrap_or(PresentPath::Compose);
        let index = candidate.filter(|_| path != PresentPath::Compose);
        if self.present_path.is_none() || self.present_path() != path {
            self.dirty.add(self.bounds());
            self.trace.push(Event::Present(path));
            self.present_path = Some(path);
        }
        let bounds = self.bounds();
        for i in 0..self.surfaces.len() {
            if Some(i) != index && self.surfaces[i].held.is_some() {
                self.surfaces[i].restore_direct();
                self.surfaces[i].damage.add(bounds);
                super::hdr_surface::import(self, i);
                self.surfaces[i].damage.clear();
            }
        }
        self.presented = index.and_then(|i| self.surfaces[i].held.clone());
    }
}
