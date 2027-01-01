//! The scale each surface belongs at, and the size limits its next commit applies.

use wayland_server::Resource;
use wm_core_api::floating::Limits;
use wm_output::outputs;
use wm_output::scale::Scale;
use wm_state::{State, Surface, SurfaceIndex};

/// Surface scale behaviour of the surface.
pub trait SurfaceScaleSurface {
    /// Sends the surface scale as `wp_fractional_scale_v1.preferred_scale`
    /// and `wl_surface.preferred_buffer_scale` (rounded up).
    fn send_preferred_scale(&self);
    /// The size limits the next commit applies.
    fn next_limits(&self) -> Limits;
    /// Root surfaces place themselves; subsurfaces and popups follow their parent.
    fn is_child(&self) -> bool;
}

impl SurfaceScaleSurface for Surface {
    fn send_preferred_scale(&self) {
        if let Some(object) = &self.scaling.fractional {
            object.preferred_scale(self.scale.units_120());
        }

        if self.obj.version() >= 6 {
            self.obj.preferred_buffer_scale(self.scale.integer_ceil());
        }
    }

    #[inline]
    fn next_limits(&self) -> Limits {
        if self.x.client.is_some() {
            self.window.pending_limits
        } else {
            scaled(self.window.pending_limits, |size| {
                self.scale.size_to_physical(size)
            })
        }
    }

    #[inline]
    fn is_child(&self) -> bool {
        self.sub.is_some() || self.popups.xdg.is_some()
    }
}

/// Both limits through `convert`; unset ones stay unset.
pub fn scaled(limits: Limits, convert: impl Fn((i32, i32)) -> (i32, i32)) -> Limits {
    Limits {
        min: convert(limits.min),
        max: convert(limits.max),
    }
}

/// Where surfaces are, as far as their scale goes.
pub trait SurfaceTargetScaleState {
    /// Output index root surface `index` is on: layer surfaces their output
    /// (the primary one once it is gone), windows the output their tile
    /// overlaps most (else their workspace's output), anything else the
    /// output its rectangle overlaps most.
    fn root_output(&self, index: usize) -> usize;
    /// Root of surface `index`: its parent chain followed to the end.
    fn root_of(&self, index: usize) -> usize;
    /// Scale surface `index` belongs at: its output's, or its root's for
    /// subsurfaces and popups.
    fn target_scale(&self, index: usize) -> Scale;
    /// Whether window `index` is hidden because the output it was on is away. It keeps its
    /// scale: its client has no reason to draw again when that output returns.
    fn waits_for_output(&self, index: usize) -> bool;
    /// `target_scale`, with parent chains resolved through `parents` when given.
    fn target_scale_in(&self, index: usize, parents: Option<&SurfaceIndex>) -> Scale;
}

impl SurfaceTargetScaleState for State {
    fn root_output(&self, index: usize) -> usize {
        let surface = &self.surfaces[index];
        let focused = self.model.focused_monitor();

        if surface.layer_shell.role.is_some() {
            return self
                .outputs
                .iter()
                .position(|output| output.id == surface.layer_shell.output)
                .unwrap_or(0);
        }

        let rect = self.model.rect(surface.id).or(surface.rect);
        let overlap = rect.and_then(|rect| outputs::most_overlap(&self.outputs, rect));

        overlap
            .or_else(|| self.model.window_monitor(surface.id))
            .unwrap_or(focused)
    }

    // perf-ok: one walk for one surface; loops over many surfaces pass a `SurfaceIndex`.
    fn root_of(&self, index: usize) -> usize {
        let mut current = index;

        for _ in 0..self.surfaces.len() {
            let surface = &self.surfaces[current];
            let parent = surface
                .sub
                .as_ref()
                .map(|sub| &sub.parent)
                .or_else(|| surface.popups.xdg.as_ref().map(|popup| &popup.parent));
            let parent = parent.and_then(|obj| self.surfaces.iter().position(|p| p.obj == *obj));

            let Some(parent) = parent else {
                break;
            };

            current = parent;
        }

        current
    }

    #[inline]
    fn target_scale(&self, index: usize) -> Scale {
        self.target_scale_in(index, None)
    }

    fn waits_for_output(&self, index: usize) -> bool {
        let surface = &self.surfaces[index];
        let away = surface
            .last_output
            .is_some_and(|id| !self.outputs.iter().any(|output| output.id == id));

        away && self.model.workspace_of(surface.id).is_some()
            && self.model.window_monitor(surface.id).is_none()
    }

    fn target_scale_in(&self, index: usize, parents: Option<&SurfaceIndex>) -> Scale {
        if self.waits_for_output(index) {
            return self.surfaces[index].decoration.scale;
        }

        if self.outputs.len() == 1 {
            return self.outputs[0].scale;
        }

        if let Some(output) = self.surfaces[index]
            .lock
            .as_ref()
            .and_then(|lock| lock.output(&self.session.lock, &self.outputs))
        {
            return output.scale;
        }

        if self.surfaces[index].is_child() {
            let root = parents.map_or_else(
                || self.root_of(index),
                |parents| parents.root(&self.surfaces, index),
            );
            return self.surfaces[root].decoration.scale;
        }

        self.outputs[self.root_output(index)].scale
    }
}
