//! Per-surface scale: each surface takes the scale of the output it
//! overlaps most; subsurfaces and popups follow their root. A change
//! resamples the shown image, resends the preferred scale and reconfigures.

use super::{State, Surface, SurfaceIndex};
use crate::commit::scaled::rescale::ScaledRescaleStateOps as _;
use crate::render::corner_key::CornerOutlineState as _;
use crate::scale::Scale;
use crate::trace::Event;
use wm_commit_intake::surface_scale::scaled;
pub(crate) use wm_commit_intake::surface_scale::{SurfaceScaleSurface, SurfaceTargetScaleState};

/// Surface scale behaviour of the compositor.
pub(crate) trait SurfaceScaleState {
    /// Scale of the focused output, where new surfaces appear.
    fn focused_output_scale(&self) -> Scale;
    /// Moves surface `index` to the scale it belongs at, if it changed.
    /// Commits run it first, so a new popup or layer surface is placed at
    /// its output's scale from its first buffer.
    fn sync_surface_scale(&mut self, index: usize);
    /// `sync_surface_scale`, with parent chains resolved through `parents` when given.
    fn sync_surface_scale_in(&mut self, index: usize, parents: Option<&SurfaceIndex>);
    /// Gives every surface the scale of its output: roots first, then
    /// children from their roots. Runs before each arrange.
    fn assign_surface_scales(&mut self);
    /// Only the dragged tree changes output while its grab is moving.
    fn assign_dragged_surface_scales(&mut self, id: u32);
    /// Moves surface `index` to `scale`: resamples its image, recomputes its
    /// window geometry and size limits, resends the preferred scale and forgets
    /// the last configure, whose size was in the old logical units.
    fn change_surface_scale(&mut self, index: usize, scale: Scale);
}

impl SurfaceScaleState for State {
    fn focused_output_scale(&self) -> Scale {
        let index = self.model.focused_monitor();

        self.outputs
            .get(index)
            .map_or(self.scale, |output| output.scale)
    }

    #[inline]
    fn sync_surface_scale(&mut self, index: usize) {
        self.sync_surface_scale_in(index, None);
    }

    fn sync_surface_scale_in(&mut self, index: usize, parents: Option<&SurfaceIndex>) {
        let decoration_scale = self.target_scale_in(index, parents);

        let scale = if self.surfaces[index].x.client.is_some() {
            self.xscale()
        } else {
            decoration_scale
        };
        let surface = &mut self.surfaces[index];

        if surface.decoration.scale != decoration_scale {
            surface.decoration.scale = decoration_scale;

            if surface.decoration.border
                && let Some(rect) = surface.rect
            {
                self.dirty.add(rect);
            }
        }

        if surface.scale != scale {
            self.change_surface_scale(index, scale);
        }
    }

    fn assign_surface_scales(&mut self) {
        for index in 0..self.surfaces.len() {
            if !self.surfaces[index].is_child() {
                self.sync_surface_scale(index);
            }
        }

        // Scale changes leave the surface list and its parent links as they are.
        if self.surfaces.iter().any(Surface::is_child) {
            let mut parents = std::mem::take(&mut self.scratch.arrange.parents);
            let multi_output = self.outputs.len() > 1;
            if multi_output {
                parents.rebuild(&self.surfaces);
            }

            for index in 0..self.surfaces.len() {
                if self.surfaces[index].is_child() {
                    self.sync_surface_scale_in(index, multi_output.then_some(&parents));
                }
            }

            self.scratch.arrange.parents = parents;
        }
    }

    fn assign_dragged_surface_scales(&mut self, id: u32) {
        let Some(root) = self.surfaces.iter().position(|surface| surface.id == id) else {
            return;
        };

        self.sync_surface_scale(root);

        if !self.surfaces.iter().any(Surface::is_child) {
            return;
        }

        let mut parents = std::mem::take(&mut self.scratch.arrange.parents);
        parents.rebuild(&self.surfaces);

        for index in 0..self.surfaces.len() {
            if self.surfaces[index].is_child() && parents.root(&self.surfaces, index) == root {
                self.sync_surface_scale_in(index, Some(&parents));
            }
        }

        self.scratch.arrange.parents = parents;
    }

    fn change_surface_scale(&mut self, index: usize, scale: Scale) {
        let surface = &mut self.surfaces[index];
        let applied = surface.next_limits();
        let staged =
            surface.window.limits.min != applied.min || surface.window.limits.max != applied.max;
        let from = std::mem::replace(&mut surface.scale, scale);
        self.rescale_image(index);

        let surface = &mut self.surfaces[index];

        // New limits wait for their commit; the ones in force only move.
        surface.window.limits = if staged {
            scaled(surface.window.limits, |size| {
                scale.size_to_physical(from.size_to_logical(size))
            })
        } else {
            surface.next_limits()
        };
        surface.material.blur.set_scale(scale);
        surface.refresh_geometry();
        surface.configures.sent = None;
        surface.send_preferred_scale();

        if let Some(rect) = surface.rect {
            self.dirty.add(rect);
        }

        let text = format!("surface-scale {} {}", surface.id, scale.label());
        self.update_outline_corners(index, None);
        self.trace.push(Event::Text(text.into()));
    }
}

#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn retained_corners_are_detected_again_at_each_surface_scale() {
    use crate::state::PixelStorage;
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.x.window = Some(7);
    surface.image.alpha = true;
    surface.image.committed = true;
    surface.image.w = 64;
    surface.image.h = 64;
    surface.image.pixels = PixelStorage::new(64 * 64 * 4);
    surface.scale = Scale::ONE;

    for y in 0_i32..64 {
        for x in 0_i32..64 {
            let dx = (12 - x.min(63 - x)).max(0);
            let dy = (12 - y.min(63 - y)).max(0);
            if dx * dx + dy * dy <= 144 {
                surface.image.pixels[((y * 64 + x) * 4 + 3) as usize] = 255;
            }
        }
    }

    state.update_outline_corners(1, None);
    let original = state.surfaces[1].decoration.corners.radius();
    assert!((9..=15).contains(&original));
    for units in [180, 240, 120] {
        let scale = Scale::from_120(units);
        state.change_surface_scale(1, scale);
        let surface = &state.surfaces[1];
        assert_eq!(surface.geometry_rect().w, scale.to_physical(64));
        let detected = surface.decoration.corners.radius();
        assert!(
            (detected - scale.to_physical(original)).abs() <= 3,
            "{units}: {detected}"
        );
    }
}
