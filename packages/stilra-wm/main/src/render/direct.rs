//! A client buffer may back both a committed surface and an outstanding frame.
mod scanout;
pub(crate) use scanout::DirectScanout;

use super::{Rect, State, Surface, direct_source::BufferInfo, image_rect, visibility};
use crate::handlers::Buffer;
use crate::handlers::content_type::Kind;
use crate::trace::Event;
use std::sync::atomic::Ordering;
use stilra_color::{ColorDescription, Transfer};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PresentPath {
    Compose,
    Direct,
    /// A shm frame copied into a KMS dumb buffer.
    DirectCopy,
}

pub(crate) struct DirectPresent {
    resource: WlBuffer,
}

impl DirectPresent {
    pub(crate) fn from_resource(buffer: &WlBuffer) -> Option<Self> {
        buffer.data::<Buffer>().map(|_| Self::hold(buffer))
    }

    pub(super) fn hold(buffer: &WlBuffer) -> Self {
        // Dma-buf releases follow `Surface::dma`, which keeps the leased buffer current.
        if let Some(shm) = buffer.data::<Buffer>() {
            shm.uses.fetch_add(1, Ordering::Relaxed);
        }

        Self {
            resource: buffer.clone(),
        }
    }

    /// Keep the submitted resource available to backends that import native buffers.
    pub(crate) fn buffer(&self) -> &WlBuffer {
        &self.resource
    }

    pub(crate) fn shm(&self) -> &Buffer {
        self.buffer().data::<Buffer>().unwrap()
    }

    pub(crate) fn fault(&self) {
        let message = if self.is_shm() {
            "unreadable shm buffer"
        } else {
            "unreadable dma-buffer"
        };

        self.resource.post_error(0u32, message);
    }
}

impl Clone for DirectPresent {
    fn clone(&self) -> Self {
        Self::hold(&self.resource)
    }
}

impl Drop for DirectPresent {
    fn drop(&mut self) {
        let Some(shm) = self.resource.data::<Buffer>() else {
            return;
        };

        if shm.uses.fetch_sub(1, Ordering::AcqRel) == 1 && self.resource.is_alive() {
            self.resource.release();
        }
    }
}

impl Surface {
    /// Copies a CPU-readable held buffer into surface pixels; true when it was a dma-buf.
    /// GPU leases go through `State::restore_lease`.
    pub(crate) fn restore_direct(&mut self) -> bool {
        let Some(frame) = self.held.take() else {
            return false;
        };

        let Some(source) = frame.source() else {
            return false;
        };

        let stride = source.width as usize * 4;
        let rows = source.height as usize;

        let bytes = stride * rows;

        if self.image.pixels.len() != bytes {
            self.image.pixels = crate::state::PixelStorage::new(bytes);
        }

        self.image
            .solid_rows
            .resize(if source.alpha { rows } else { 0 }, None);
        if !source.copy_rows((0, 0), &mut self.image.pixels, stride, stride, rows) {
            frame.fault();
        }

        if frame.is_shm() {
            frame.shm().map.discard_resident_pages();
        }

        self.image.solid_rows.fill(None);

        !frame.is_shm()
    }
}

/// Counts copies of client dma-buf pixels into surface pixels; flows assert none while
/// the buffer is scanned out.
pub(crate) fn trace_import(trace: &mut crate::trace::Trace, id: u32) {
    trace.push(Event::Number("dmabuf-import", id.into()));
}

impl State {
    pub(crate) fn present_path(&self) -> PresentPath {
        self.direct.path.unwrap_or(PresentPath::Compose)
    }

    fn top_candidate(&self) -> Option<&Surface> {
        if self.bell_flash_rect().is_some()
            || self.overlays.banner.is_some()
            || self.veil_active()
            || self.render.anim.moving()
        {
            return None;
        }

        let bounds = self.drawn_area();
        let scene = crate::effects::Scene {
            surfaces: &self.surfaces,
            model: &self.model,
            bounds,
            background: self.desktop_pixel(),
        };

        let surface = scene
            .ordered()
            .filter(|surface| surface.rect.is_some() && self.reaches_drawn(surface))
            .last()?;

        (surface.mapped
            && !surface.decoration.border
            && (!self.model.floating(surface.id) || self.model.fullscreen(surface.id))
            && surface.full_opacity()
            && surface.material.effects == Default::default()
            && surface.scaling.placement.is_none()
            && image_rect(surface) == bounds
            && surface.buffer_rect() == bounds)
            .then_some(surface)
    }

    fn matches_output(&self, surface: &Surface, ten_bit: bool) -> bool {
        self.render.sdr_output.is_none()
            && self
                .render
                .output_color
                .as_ref()
                .is_none_or(|output| !output.needs_icc_pass())
            && ten_bit == self.render.output_color.is_some()
            && self.color_reaches_output(surface)
    }

    /// Whether a buffer in `surface`'s color description is the output's signal as
    /// it is: the output's own description, or PQ content the compositor would
    /// convert by the identity (`Transform::is_identity`: same primaries and
    /// transfer, no tone mapping, no output tuning). The KMS HDR metadata always
    /// describes the output (`backend/kms/hdr_metadata.rs`), never the client.
    pub(crate) fn color_reaches_output(&self, surface: &Surface) -> bool {
        let source = self.surface_color(surface);

        match self.render.output_color.as_deref() {
            None => *source == ColorDescription::default(),
            Some(output) => {
                *source == output.description
                    || (source.transfer == Transfer::Pq
                        && output.surface_transform(source, false).is_identity())
            }
        }
    }

    pub(crate) fn retain_candidate(&self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let Some(buffer) = surface.staged.buffer.as_set() else {
            return false;
        };

        let Some(source) = BufferInfo::of(buffer) else {
            return false;
        };

        // A capture forces composition; a retained buffer would drop the
        // surface's converted image on every commit.
        if self.capture.blocks_direct() || !surface.full_opacity() {
            return false;
        }

        // KMS overlay planes show dma-bufs as they are; the planner checked the colour.
        let dmabuf = buffer
            .data::<crate::handlers::linux_dmabuf::Image>()
            .is_some();

        if dmabuf && surface.mapped && self.overlay_shows(surface.id) {
            return true;
        }

        let drawn = self.drawn_area();

        // GPU dma-bufs have no CPU view; only a KMS plane presents them.
        (source.readable || self.direct.scanout.is_some())
            && (source.width, source.height) == (drawn.w, drawn.h)
            && (!source.alpha
                || surface
                    .regions
                    .opaque
                    .covers(Rect::new(0, 0, drawn.w, drawn.h)))
            && self.matches_output(surface, source.ten_bit)
            && (!surface.mapped
                || (self.top_candidate().is_some_and(|top| top.id == surface.id)
                    && self.primary_allows(surface.id)))
            && self.lease_path(buffer) != PresentPath::Compose
    }

    pub(crate) fn prepare_import(&mut self, index: usize, retain: bool) {
        if retain {
            return;
        }

        // A null attach unmaps: the leased pixels are never shown again, so skip the copy.
        let unmapping = matches!(
            self.surfaces[index].staged.buffer,
            crate::handlers::staged::Update::Clear
        );

        if unmapping {
            self.surfaces[index].held = None;
        } else if !self.surfaces[index].staged.buffer.is_preserved() && self.restore_lease(index) {
            trace_import(&mut self.trace, self.surfaces[index].id);
        }
    }

    fn direct_surface(&self) -> Option<usize> {
        let surface = self
            .top_candidate()
            .filter(|_| !self.capture.blocks_direct())
            .filter(|surface| self.primary_allows(surface.id))?;
        let ten_bit = surface.held.as_ref()?.ten_bit();

        (visibility::opaque_image(surface, self.drawn_area())
            && self.matches_output(surface, ten_bit))
        .then(|| {
            self.surfaces
                .iter()
                .position(|w| w.id == surface.id)
                .unwrap()
        })
    }

    pub(crate) fn prepare_present(&mut self) {
        self.show_renderer_notice();
        self.lock_composing();
        self.render
            .anim
            .session_composing(self.clock.seq.wrapping_add(1));
        self.note_black_composing();

        // Every scene change adds output damage, including a newly held buffer
        // (`State::import_shm`), so a clean frame keeps the last plan.
        let cursor_changed = self
            .direct
            .planes
            .as_ref()
            .is_some_and(|planner| planner.cursor_changed(self.pointer.cursor.generation()));

        if self.direct.planes.is_some() && (!self.dirty.is_empty() || cursor_changed) {
            self.plan_planes();
        }

        if self.direct.path == Some(PresentPath::Compose)
            && self.surfaces.iter().all(|surface| surface.held.is_none())
        {
            return;
        }

        let candidate = self.direct_surface();
        let path = candidate
            .map(|index| self.lease_path(self.surfaces[index].held.as_ref().unwrap().buffer()))
            .unwrap_or(PresentPath::Compose);
        let direct_index = candidate.filter(|_| path != PresentPath::Compose);

        if let Some(index) = direct_index {
            stilra_trace::profile::instant!(
                "surface-direct",
                [self.surfaces[index].id.into(), 0, 0, 0]
            );
        }

        let async_flip = self.direct.allow_tearing
            && direct_index.is_some_and(|index| {
                let surface = &self.surfaces[index];
                let wants_async = surface.hints.tearing.current
                    || (!surface.hints.tearing.requested()
                        && surface.hints.content_type.current() == Kind::Game);

                wants_async && !surface.frames.timing.ready && self.model.fullscreen(surface.id)
            });

        if self.direct.path.is_none() || self.direct.async_flip != async_flip {
            self.trace.push(Event::Flip(async_flip));
            self.direct.async_flip = async_flip;
        }

        if self.direct.path.is_none() || self.present_path() != path {
            self.dirty.add(self.drawn_area());
            self.trace.push(Event::Present(path));
            self.direct.path = Some(path);
        }

        for index in 0..self.surfaces.len() {
            let surface = &self.surfaces[index];
            let leased = surface.held.is_some()
                && !self.overlay_shows(surface.id)
                && surface.output.is_none_or(|output| self.views.draws(output));

            if Some(index) != direct_index && leased {
                if self.restore_lease(index) {
                    trace_import(&mut self.trace, self.surfaces[index].id);
                }

                // Restore the full current image without consuming damage already
                // received for the next wl_surface.commit.
                let surface = &mut self.surfaces[index];
                let full = super::Damage::full(surface.image.w, surface.image.h);
                let pending = std::mem::replace(&mut surface.damage, full);
                super::hdr_surface::import(self, index);
                self.surfaces[index].damage = pending;
            }
        }

        self.direct.presented = direct_index.and_then(|index| self.surfaces[index].held.clone());
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
