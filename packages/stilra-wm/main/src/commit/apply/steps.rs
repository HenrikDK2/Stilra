use super::*;
use crate::commit::apply::finish::ApplyFinishStateOps as _;
use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::cursor_surface::CursorSurfaceStateOps as _;
use crate::commit::fast::FastStateOps as _;
use crate::commit::representation::RepresentationSurfaceOps as _;
use crate::input::pointer::motion::PointerMotionState as _;
use crate::render::animation::hooks::AnimationHooksState as _;
use crate::render::animation::session::AnimationSessionState as _;
use crate::render::corner_key::CornerOutlineState as _;
use crate::render::effects::{EffectsState as _, EffectsSurface as _};
use crate::state::contracts::InputMethodPopupState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::surface_scale::SurfaceScaleSurface as _;
use crate::window_management::toplevel::ToplevelSurface as _;
use crate::window_management::window::WindowSurface as _;
use wm_focus::drag_icon::DragIconState as _;

use crate::state::Configure;
use wm_commit_model::direct::DirectPresent;

/// What the commit's staged state changed, for the later steps.
pub(crate) struct Staged {
    pub reconvert: bool,
    pub color_changed: bool,
    pub effects_changed: bool,
}

/// What the pending surface state and the buffer attach decided about the layout.
#[derive(Default)]
pub(crate) struct Pass {
    pub(super) map_change: bool,
    pub(super) mapped_layer: Option<bool>,
    pub(super) opened: Option<u32>,
    limits_changed: bool,
    became_fixed: bool,
    old_format: (bool, i32, i32),
}

/// `State` operations of this module.
pub(crate) trait ApplyStepsStateOps {
    /// Applies the staged protocol state (tearing, representation, colour, regions).
    fn apply_staged(&mut self, index: usize) -> Staged;

    /// Applies the pending window state; the layout change is decided by the later steps.
    fn apply_pending(&mut self, index: usize) -> Pass;

    /// The first configure of a popup, layer surface or toplevel.
    fn first_configure(&mut self, index: usize, popup_rect: Option<(Rect, Rect)>, bounds: Rect);

    /// Finishes the import: scaled import, geometry, colour pixels and damage.
    fn settle_import(
        &mut self,
        index: usize,
        color_changed: bool,
        preserve_read_white: bool,
        lease: Option<&DirectPresent>,
    );

    /// Applies size hints and effect changes, then arranges the windows.
    fn apply_hints(&mut self, index: usize, staged: &Staged, pass: Pass);
}

impl ApplyStepsStateOps for State {
    fn apply_staged(&mut self, index: usize) -> Staged {
        let s = &mut self.surfaces[index];

        if let Some(hint) = s.hints.tearing.commit_slot(s.sub.is_some()).take() {
            s.hints.tearing.current = hint;
        }

        let reconvert =
            s.apply_representation(&mut self.trace) && s.staged.buffer.as_set().is_none();

        self.commit_cursor_surface(index);

        let s = &mut self.surfaces[index];
        let color_changed = s.apply_color(&mut self.trace);

        if let Some(region) = s.regions.pending_opaque.take() {
            s.regions.opaque = region;
        }

        let pending_input = std::mem::take(&mut s.regions.pending_input);
        let input_region_changed =
            !matches!(pending_input, crate::state::InputRegionUpdate::Preserve);
        pending_input.apply(&mut s.regions.input);
        if input_region_changed {
            self.pointer.motion.invalidate_hit_cache();
        }

        let blur_changed = s
            .material
            .blur
            .commit_slot(s.sub.is_some())
            .take()
            .is_some_and(|region| s.material.blur.apply(&region, s.scale));

        let alpha_changed = s
            .hints
            .alpha_modifier
            .commit_slot(s.sub.is_some())
            .take()
            .is_some_and(|factor| s.hints.alpha_modifier.apply(factor));

        if let Some(kind) = s
            .hints
            .content_type
            .commit_slot(s.sub.is_some())
            .take()
            .filter(|kind| s.hints.content_type.apply(*kind))
        {
            let surface = s.id;
            self.trace.push(Event::Protocol(
                crate::trace::protocol::ProtocolEvent::ContentType { surface, kind },
            ));
        }

        Staged {
            reconvert,
            color_changed,
            effects_changed: blur_changed || alpha_changed,
        }
    }

    fn apply_pending(&mut self, index: usize) -> Pass {
        let s = &mut self.surfaces[index];
        crate::profile::surfaces::applied(s);

        if let Some(serial) = s.xwayland.pending_serial.take() {
            s.x.serial = Some(serial);
            self.x.windows_changed = true;
        }

        let limits = s.next_limits();
        let limits_changed = s.window.limits.min != limits.min || s.window.limits.max != limits.max;
        let became_fixed = !s.window.limits.fixed() && limits.fixed();
        s.window.limits = limits;

        if let Some(geometry) = s.content.pending.take() {
            s.content.committed = Some(geometry);
        }

        let map_change =
            s.layer_shell.role.is_some() && s.layer_shell.layout != s.layer_shell.pending_layout;

        if map_change {
            if s.order.layer != s.layer_shell.pending_layout.stack
                && let Some(rect) = s.rect
            {
                self.dirty.add(rect);
            }

            s.layer_shell.layout = s.layer_shell.pending_layout;
            s.order.layer = s.layer_shell.layout.stack;
        }

        let old_format = (s.image.alpha, s.image.w, s.image.h);

        Pass {
            map_change,
            mapped_layer: None,
            opened: None,
            limits_changed,
            became_fixed,
            old_format,
        }
    }

    fn first_configure(&mut self, index: usize, popup_rect: Option<(Rect, Rect)>, bounds: Rect) {
        let s = &mut self.surfaces[index];

        if !s.mapped && s.configures.sent.is_none() {
            if let (Some(p), Some(x), Some((parent, r))) = (&mut s.popups.xdg, &s.xdg, popup_rect) {
                let (local_x, local_y, w, h) = s.scale.rect_to_logical((
                    r.x.saturating_sub(parent.x),
                    r.y.saturating_sub(parent.y),
                    r.w,
                    r.h,
                ));
                p.role.configure(local_x, local_y, w, h);
                self.serial = self.serial.wrapping_add(1);
                x.configure(self.serial);
                p.pending_configure = false;
                s.configures.sent = Some(Configure {
                    w: r.w,
                    h: r.h,
                    active: false,
                    fullscreen: false,
                });
            } else if let Some(p) = &mut s.popups.xdg {
                p.pending_configure = true;
            } else if let Some(role) = &s.layer_shell.role {
                // The first configure is sized for the surface's own output.
                let Some(monitor) = self
                    .outputs
                    .iter()
                    .position(|output| output.id == s.layer_shell.output)
                else {
                    // The output went away before the client heard of it.
                    role.closed();
                    return;
                };
                let area = if s.layer_shell.layout.zone < 0 {
                    self.outputs[monitor].canvas
                } else {
                    self.model.monitor_area(monitor)
                };
                let r = s.layer_shell.layout.to_physical(s.scale).rect(area);
                self.serial = self.serial.wrapping_add(1);
                let (w, h) = s.scale.size_to_logical((r.w, r.h));
                role.configure(self.serial, w as u32, h as u32);
                s.configures.sent = Some(Configure {
                    w: r.w,
                    h: r.h,
                    active: false,
                    fullscreen: false,
                });
            } else if s.window.toplevel.is_some() {
                s.window.prefer_size = s.starts_floating(&self.style.apps, &self.model);
                s.queue_initial_toplevel_configure(&self.model, bounds, &self.style.apps);
            }
        }
    }

    fn settle_import(
        &mut self,
        index: usize,
        color_changed: bool,
        preserve_read_white: bool,
        lease: Option<&DirectPresent>,
    ) {
        self.finish_scaled_import(index);
        self.commit_drag_icon(index);

        if self.surfaces[index].refresh_geometry()
            && let Some(rect) = self.surfaces[index].rect
        {
            self.dirty.add(rect);
        }

        if self.surfaces[index].held.is_none() {
            let surface = &self.surfaces[index];
            let needs_color_pixels = (surface.captured
                || self.views.any_hdr(self.render.output_color.is_some()))
                && *surface.current_color() != stilra_color::ColorDescription::default();

            if color_changed || needs_color_pixels {
                crate::commit::dmabuf::recolor::refresh_color(self, index);
            }

            let read_white = if preserve_read_white {
                crate::render::hdr_surface::ReadWhite::Preserve
            } else {
                crate::render::hdr_surface::ReadWhite::Clear
            };

            crate::render::hdr_surface::import_with(self, index, read_white);
        }

        self.update_outline_corners(index, lease.map(|lease| lease.shm()));
        self.finish_commit_damage(index);
    }

    fn apply_hints(&mut self, index: usize, staged: &Staged, mut pass: Pass) {
        let s = &mut self.surfaces[index];
        let effect_change = staged.effects_changed || s.effect_format_changed(pass.old_format);
        let id = s.id;
        let limits = s.window.limits;
        let border = s.border_width();

        let geometry_only = !pass.map_change && s.window.toplevel.is_some();
        if pass.became_fixed {
            pass.map_change |=
                s.float_from_hint(&mut self.model, &self.style.apps, &mut self.trace);
        }

        if pass.limits_changed && limits.fixed() {
            pass.map_change |= self.model.resize_from_hint(id, limits.min, border);
        } else if pass.limits_changed
            && self.model.floating(id)
            && let Some(r) = self.model.rect(id)
        {
            let rect = limits.centered(
                (r.x + r.w / 2, r.y + r.h / 2),
                (r.w - 2 * border, r.h - 2 * border),
                border,
            );

            if rect != r {
                self.model.recenter(id, rect);
                pass.map_change = true;
            }
        }

        if !self.tile_settled(&self.surfaces[index]) {
            pass.map_change = true;
        }

        if effect_change && !pass.map_change {
            self.resolve_effects();
        }

        if staged.effects_changed
            && let Some(rect) = self.surfaces[index].rect
        {
            // A new region changes what lies under it and what blurs above it.
            self.dirty.add(rect);
        }

        if let Some(id) = pass.opened {
            self.panel
                .launch_surface_mapped(id, self.surfaces[index].window.app_id.as_deref());
        }

        if pass.map_change && geometry_only {
            self.arrange_after_hint();
        } else if pass.map_change {
            self.arrange_after_commit(pass.mapped_layer);
            if let Some(exclusive) = pass.mapped_layer {
                self.layer_pointer_mapped(exclusive);
            }
        } else if self.surfaces[index].popups.input_method.is_some() {
            self.position_input_popups();
        }

        if let Some(id) = pass.opened {
            self.animate_open(id);
        }

        if pass.mapped_layer.is_some() {
            self.fade_panel_on_map(id);
        }
    }
}
