//! A client buffer may back both a committed surface and an outstanding frame.
use crate::commit::color::ColorStateOps as _;
use crate::commit::hints::HintsSurfaceOps as _;
use crate::handlers::session::session_lock::presented::SessionLockPresentedState as _;
use crate::handlers::session::system_bell::SessionSystemBellState as _;
use crate::render::direct_source::DirectSourceState;
use crate::render::fill::FillState as _;
use crate::render::gpu::options::GpuOptionsCrateState;
use crate::render::hdr_surface::shown::HdrShownState;
use crate::render::plane_lease::{PlaneLeasePeerState, PlaneLeaseState};
use crate::render::planes::scene::PlanesSceneState as _;
use crate::render::views::frame::ViewsFrameState as _;
use crate::session::idle::blank::IdleBlankState as _;
use crate::session::idle::veil::IdleVeilState as _;
mod scanout;
use crate::render::hdr_surface::shown::hdr_output_copy;
pub(crate) use scanout::DirectScanout;
use wm_commit_model::direct::Pixel;

use super::direct_source::BufferInfo;
use super::{Rect, State, Surface, image_rect, visibility};
use crate::commit::hints::ContentKind;
use crate::trace::Event;
use stilra_color::{ColorDescription, Transfer};
use wayland_server::Resource;
#[cfg(feature = "unit-tests")]
use wayland_server::protocol::wl_buffer::WlBuffer;
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::Buffer;
pub(crate) use wm_commit_model::direct::DirectPresent;
pub(crate) use wm_trace_model::PresentPath;

/// Direct behaviour of the surface.
pub(crate) trait DirectSurface {
    /// Copies a CPU-readable held buffer into surface pixels; true when it was a dma-buf.
    /// GPU leases go through `State::restore_lease`.
    fn restore_direct(&mut self) -> bool;
}

impl DirectSurface for Surface {
    fn restore_direct(&mut self) -> bool {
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
        if !source.copy_rows(
            Pixel::default(),
            &mut self.image.pixels,
            stride,
            stride,
            rows,
        ) {
            frame.fault();
        }

        if frame.is_shm() {
            frame.shm().map.discard_resident_pages();
        }

        self.image.solid_rows.fill(None);

        !frame.is_shm()
    }
}

/// Direct behaviour of the compositor.
pub(crate) trait DirectState {
    fn present_path(&self) -> PresentPath;
    /// A plane must show the same colors as composition. Only the opaque
    /// fullscreen copy path in `hdr_surface::plan` bypasses output tuning.
    /// Even that path must preserve every possible PQ code to use a plane.
    fn color_reaches_output(&self, surface: &Surface) -> bool;
    fn retain_candidate(&self, index: usize) -> bool;
    fn prepare_import(&mut self, index: usize, retain: bool);
    /// Whether this frame may submit an async page flip: either the previous
    /// present was already async or the current direct-scanout candidate wants one.
    fn may_async_flip(&self) -> bool;
    fn prepare_present(&mut self);
}

impl DirectState for State {
    #[inline]
    fn present_path(&self) -> PresentPath {
        self.direct.path.unwrap_or(PresentPath::Compose)
    }

    fn color_reaches_output(&self, surface: &Surface) -> bool {
        let source = self.surface_color(surface);

        match self.render.output_color.as_deref() {
            None => *source == ColorDescription::default(),
            Some(output) => {
                let copy = hdr_output_copy(
                    self,
                    surface,
                    source,
                    visibility::opaque_image(surface, image_rect(surface)),
                );
                source.transfer == Transfer::Pq
                    && output.surface_transform(source, copy).is_identity()
            }
        }
    }

    fn retain_candidate(&self, index: usize) -> bool {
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
        let dmabuf = buffer.data::<wm_buffer::dmabuf::Image>().is_some();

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

    fn prepare_import(&mut self, index: usize, retain: bool) {
        if retain {
            return;
        }

        // A null attach unmaps: the leased pixels are never shown again, so skip the copy.
        let unmapping = matches!(
            self.surfaces[index].staged.buffer,
            wm_buffer::staged::Update::Clear
        );

        if unmapping {
            self.surfaces[index].held = None;
        } else if !self.surfaces[index].staged.buffer.is_preserved() && self.restore_lease(index) {
            trace_import(&mut self.trace, self.surfaces[index].id);
        }
    }

    fn may_async_flip(&self) -> bool {
        self.direct.async_flip
            || (self.direct.allow_tearing
                && self
                    .direct_surface()
                    .is_some_and(|index| self.wants_async_flip(index)))
    }

    fn prepare_present(&mut self) {
        self.show_renderer_notice();
        self.lock_composing();
        self.render
            .anim
            .session_composing(self.clock.seq.wrapping_add(1));
        self.note_black_composing();

        // Every scene change adds output damage, including a newly held buffer
        // (`State::import_shm`), so a clean frame keeps the last plan.
        let cursor_changed = self.direct.planes.as_ref().is_some_and(|planner| {
            planner.cursor_changed(self.pointer.cursor.generation())
                || planner.software_cursor_moved(self.plane_cursor().rect)
        });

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
            && direct_index.is_some_and(|index| self.wants_async_flip(index));

        if self.direct.path.is_none() || self.direct.async_flip != async_flip {
            self.trace.push(Event::Flip(async_flip));
            self.direct.async_flip = async_flip;
        }

        if self.direct.path.is_none() || self.present_path() != path {
            self.dirty.add(self.drawn_area());
            self.trace.push(Event::Present(path));
            self.direct.path = Some(path);
        }

        self.restore_composing_leases(direct_index);
        self.direct.presented = direct_index.and_then(|index| self.surfaces[index].held.clone());
    }
}

/// Direct behaviour of the compositor.
trait DirectOwnState {
    fn top_candidate(&self) -> Option<&Surface>;
    fn matches_output(&self, surface: &Surface, ten_bit: bool) -> bool;
    fn direct_surface(&self) -> Option<usize>;
    fn wants_async_flip(&self, index: usize) -> bool;
}

impl DirectOwnState for State {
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

    fn wants_async_flip(&self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let wants_async = surface.hints.tearing.current
            || (!surface.hints.tearing.requested()
                && surface.hints.content_type.current() == ContentKind::Game);

        wants_async && !surface.frames.timing.ready && self.model.fullscreen(surface.id)
    }
}

/// Counts copies of client dma-buf pixels into surface pixels; flows assert none while
/// the buffer is scanned out.
pub(crate) fn trace_import(trace: &mut crate::trace::Trace, id: u32) {
    trace.push(Event::Number("dmabuf-import", id.into()));
}

#[cfg(feature = "unit-tests")]
mod tests;
