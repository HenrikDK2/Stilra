use super::finish::FirstMap;
use super::steps::Pass;
use crate::CommitHooks;
use crate::window::WindowSurface as _;
use wayland_server::Resource as _;
use wm_buffer::SolidPixel;
use wm_commit_model::direct::DirectPresent;
use wm_commit_pixels::dmabuf::import::DmabufImportStateOps as _;
use wm_commit_pixels::scaled::ScaledStateOps as _;
use wm_commit_pixels::shm::ShmStateOps as _;
use wm_core_api::layout::Rect;
use wm_ops_base::diagnostics::mapping::MappingSurface as _;
use wm_state::Configure;
use wm_state::State;
use wm_trace_model::Event;

/// `State` operations of this module.
pub trait ApplyAttachStateOps {
    /// Attaches the pending buffer (import, unmap or first map); `false` when the commit is abandoned.
    fn attach_buffer<H: CommitHooks>(
        &mut self,
        index: usize,
        pass: &mut Pass,
        _: (Option<&DirectPresent>, bool),
        bounds: Rect,
    ) -> bool;
}

impl ApplyAttachStateOps for State {
    fn attach_buffer<H: CommitHooks>(
        &mut self,
        index: usize,
        pass: &mut Pass,
        (lease, retain): (Option<&DirectPresent>, bool),
        bounds: Rect,
    ) -> bool {
        let s = &mut self.surfaces[index];

        wm_ops_base::profile::surfaces::attachment(s);

        if !s.staged.buffer.is_preserved() {
            s.dma.cancel_recovery();
            let buffer = std::mem::take(&mut s.staged.buffer).into_set();
            s.image.solid_pixel = None;
            s.image.committed = buffer.is_some();
            let role = s.has_role();
            let dma_buf = buffer
                .as_ref()
                .filter(|b| b.data::<wm_buffer::dmabuf::Image>().is_some())
                .cloned();
            if dma_buf.is_none() {
                s.dma.leave_copy_path();
            }

            let next = dma_buf.as_ref().filter(|_| role).cloned();

            if s.dma.current != next {
                if let Some(planner) = &mut self.direct.planes {
                    planner.clear_surface_rejections(s.id);
                }
                self.sync
                    .release
                    .retire(std::mem::replace(&mut s.dma.current, next));
            }

            if !role {
                self.sync.release.retire(dma_buf);
            }

            match buffer {
                Some(buf) => {
                    let imported = role && self.import_dma(index, &buf, retain);

                    if let Some(attachment) = lease.filter(|_| role)
                        && !self.import_shm(index, attachment, retain)
                    {
                        return false;
                    }

                    let solid = buf.data::<SolidPixel>();

                    if let Some(pixel) = solid {
                        if role {
                            self.import_solid(index, pixel.0);
                        }

                        buf.release();
                    }

                    if imported || (role && (lease.is_some() || solid.is_some())) {
                        self.mapped_buffer(index, pass, bounds);
                    }
                }
                None => {
                    pass.map_change |= H::unmap_surface(self, index);
                }
            }
        }

        true
    }
}

trait ApplyAttachStateLocal {
    /// A buffer is now attached to a surface with a role: geometry, preferred size, first map.
    fn mapped_buffer(&mut self, index: usize, pass: &mut Pass, bounds: Rect);

    /// Takes the client's preferred size once its first floating configure is acknowledged.
    fn take_preferred_size(&mut self, index: usize, _: (i32, i32)) -> bool;

    /// The first time a surface with a role gets a buffer.
    fn first_map(&mut self, index: usize, pass: &mut Pass, bounds: Rect);
}

impl ApplyAttachStateLocal for State {
    fn mapped_buffer(&mut self, index: usize, pass: &mut Pass, bounds: Rect) {
        let s = &mut self.surfaces[index];

        // The window is placed from this geometry before a scaled image is resampled.
        if s.refresh_geometry()
            && s.scaling.resample
            && let Some(rect) = s.rect
        {
            self.dirty.add(rect);
        }

        let (w, h) = (s.geometry_rect().w, s.geometry_rect().h);

        let size = (w, h);

        if self.take_preferred_size(index, size) {
            pass.map_change = true;
        }

        if !self.surfaces[index].mapped {
            self.first_map(index, pass, bounds);
        }
    }

    fn take_preferred_size(&mut self, index: usize, (w, h): (i32, i32)) -> bool {
        let s = &mut self.surfaces[index];
        let mut changed = false;

        // A commit can arrive before we flush the first floating configure.
        // Take the preferred size only after sending and acknowledging it.
        if s.window.prefer_size
            && matches!(s.configures.sent, Some(Configure { w: 0, h: 0, .. }))
            && s.window.resize_serial.is_none()
            && self.model.floating(s.id)
        {
            if let Some(r) = self.model.rect(s.id) {
                let rect = s.window.limits.centered(
                    (r.x + r.w / 2, r.y + r.h / 2),
                    (w, h),
                    s.border_width(),
                );
                self.model.recenter(s.id, rect);

                if let Some(d) = self.drag.as_mut().filter(|d| d.id == s.id) {
                    d.geometry.rebase(
                        (
                            self.pointer.hover.position.0 as i32,
                            self.pointer.hover.position.1 as i32,
                        ),
                        self.model
                            .rect(s.id)
                            .expect("the dragged window is arranged"),
                    );
                }

                changed = true;
            }

            s.window.prefer_size = false;
        }

        changed
    }

    fn first_map(&mut self, index: usize, pass: &mut Pass, bounds: Rect) {
        let s = &mut self.surfaces[index];

        s.material.settings = self.style.effects.resolve(&self.style.apps, s.window());
        s.set_outline(self.style.outline);
        s.map_generation += 1;
        s.mapped = true;
        pass.mapped_layer = s.layer_exclusive();
        s.log_first_map(&mut self.diagnostics.mapping);
        pass.map_change = true;

        let actions = FirstMap::resolve(s.window.toplevel.is_some(), &s.x);
        if actions.place {
            s.map_window(&mut self.model, &self.style.apps, bounds, &mut self.trace);
        }

        if actions.announce && !s.trace.mapped {
            self.trace.push(Event::Number("map", s.id.into()));
            s.trace.mapped = true;
            pass.opened = Some(s.id);
        }
    }
}
