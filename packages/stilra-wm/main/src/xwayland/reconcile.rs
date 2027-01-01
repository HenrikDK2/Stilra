//! Pairs Xwayland surfaces with tracked X windows and places them: tiling, transients,
//! urgency, frame extents, class rules. The X side configures what this reports.

use crate::output::output_scale::xscale;
use std::collections::HashMap;
use wayland_server::{Resource, backend::ClientId};
use wm_core::layout::Rect;
use wm_xwayland::{Managed, Placement, Reconcile, Window};

use crate::{
    scale::Scale,
    state::{State, Surface},
};

impl State {
    pub(super) fn reconcile_x(&mut self, view: Reconcile<'_>) -> Placement {
        let windows = view.windows;
        let xscale = xscale(self);
        let mapped = self.pair_x_surfaces(windows, view.peer, view.resource_mask, xscale);
        let geometry_changed = self.update_x_parents(windows, xscale);

        if mapped {
            self.arrange();
        } else if geometry_changed {
            self.arrange_after_hint();
        }

        self.place_x_floating(windows, xscale);
        let (focus, managed) = self.collect_x_managed(windows);

        if focus == 0 && self.x.focus.window.is_some() {
            self.change_xfocus(None);
        }

        self.resolve_effects();
        self.shell.foreign.changed();

        Placement { focus, managed }
    }

    /// Pairs new Xwayland surfaces with their X windows and applies class, metadata and first-map requests. Returns whether a window mapped.
    fn pair_x_surfaces(
        &mut self,
        windows: &mut HashMap<u32, Window>,
        peer: &ClientId,
        resource_mask: u32,
        xscale: Scale,
    ) -> bool {
        let mut mapped = false;
        let bounds = self.bounds();

        for surf in &mut self.surfaces {
            if surf.x.window.is_none()
                && surf.x.client.as_ref() == Some(peer)
                && let Some((&id, w)) = windows.iter_mut().find(|(_, w)| {
                    (w.serial.is_some() && w.serial == surf.x.serial)
                        || w.legacy == Some(surf.obj.id().protocol_id())
                })
            {
                surf.x.window = Some(id);
                surf.x.pid = w.pid;
                w.titles.current().clone_into(&mut surf.window.title);
                surf.window.app_id = std::str::from_utf8(&w.class)
                    .ok()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned);
                surf.x.owner = id & !resource_mask;
                crate::profile::surfaces::xwayland_identity(surf);
                surf.x.override_redirect = w.override_redirect;
                // Only transients and unmanaged popups bypass the desktop.
                // Independent dialogs still own a workspace and can go fullscreen.
                surf.x.floating = w.override_redirect || w.parent.is_some();
                update_size(surf, w, xscale);
                w.changed.class = true;
                self.x.events.reserve(16);
                self.x.focus.reserve();

                if surf.mapped && !surf.x.floating {
                    surf.map_window(&mut self.model, &self.style.apps, bounds, &mut self.trace);
                    mapped = true;
                }

                if surf.mapped && !surf.x.override_redirect {
                    self.trace
                        .push(crate::trace::Event::Number("map", surf.id.into()));
                    mapped = true;
                }
            }

            let Some(w) = surf.x.window.and_then(|id| windows.get_mut(&id)) else {
                continue;
            };
            // Apply all class replies before consulting placement rules for
            // size hints delivered in the same X event batch.
            if std::mem::take(&mut w.changed.class) {
                self.panel.dirty = true;
                surf.window.app_id = std::str::from_utf8(&w.class).ok().map(str::to_owned);
                surf.material.settings = self
                    .style
                    .effects
                    .resolve(&self.style.apps, surf.window.app_id.as_deref());
                surf.set_outline(self.style.outline);
                surf.window.pass_combos.clear();

                if self.x.keys == crate::xwayland::Keys::Rules
                    && let Ok(class) = std::str::from_utf8(&w.class)
                {
                    surf.window.pass_combos.extend(
                        self.seat
                            .keys
                            .pass
                            .iter()
                            .filter(|r| r.matches(class))
                            .map(|r| r.combo),
                    );
                    surf.window.pass_combos.sort_unstable();
                    surf.window.pass_combos.dedup();
                }
            }

            if surf.mapped
                && let Some(on) = first_map(w, &mut self.panel, surf)
            {
                self.model.set_fullscreen(surf.id, on);
                mapped = true;
            }
        }

        mapped
    }

    /// Resolves parents and size hints; returns whether a hint changed geometry.
    fn update_x_parents(&mut self, windows: &mut HashMap<u32, Window>, xscale: Scale) -> bool {
        let mut geometry_changed = false;
        let mut x_index = None;

        for i in 0..self.surfaces.len() {
            let Some(w) = self.surfaces[i].x.window.and_then(|id| windows.get(&id)) else {
                continue;
            };
            if self.surfaces[i].x.floating {
                continue;
            }
            let parent = w.parent.and_then(|id| {
                let x_index = x_index.get_or_insert_with(|| x_window_index(&self.surfaces));
                x_index.get(&id).map(|&p| self.surfaces[p].id)
            });
            let surf = &mut self.surfaces[i];
            let parent_changed = surf.window.parent_id != parent;
            surf.window.parent_id = parent;
            let resized = update_size(surf, w, xscale);
            if (resized || parent_changed)
                && let Some(size) = surf.x.preferred
            {
                geometry_changed |=
                    surf.float_from_hint(&mut self.model, &self.style.apps, &mut self.trace)
                        || self
                            .model
                            .resize_from_hint(surf.id, size, surf.border_width());
            }
        }

        geometry_changed
    }

    /// Places transients and override-redirect windows relative to their parents.
    fn place_x_floating(&mut self, windows: &mut HashMap<u32, Window>, xscale: Scale) {
        let mut transient_focus = None;
        let keyboard_on_toplevel = self.focused.as_ref().is_none_or(|focused| {
            self.surfaces
                .iter()
                .any(|surface| &surface.obj == focused && Some(surface.id) == self.model.current())
        });
        let mut x_index = None;

        for i in 0..self.surfaces.len() {
            if !self.surfaces[i].mapped || !self.surfaces[i].x.floating {
                continue;
            }

            let Some(w) = self.surfaces[i].x.window.and_then(|id| windows.get(&id)) else {
                continue;
            };

            let parent = w.parent.and_then(|id| {
                let x_index = x_index.get_or_insert_with(|| x_window_index(&self.surfaces));
                x_index.get(&id).map(|&p| &self.surfaces[p])
            });
            let parent_id = parent.map(|surface| surface.id);

            let base = if self.session.lock.locked() || self.surfaces[i].x.transient_minimized {
                None
            } else {
                parent.map_or_else(|| Some(self.bounds()), |p| p.rect)
            };

            // X root units: output pixels at native scale, logical units otherwise.
            let requested = w.requested;
            let (left, top, width, height) =
                xscale.rect_to_physical((requested.x, requested.y, requested.w, requested.h));
            let requested = Rect::new(left, top, width, height);

            let r = base.map(|p| {
                if w.override_redirect {
                    requested
                } else {
                    let (width, height) = w
                        .preferred_size(xscale)
                        .unwrap_or((requested.w, requested.h));
                    let width = width.clamp(1, p.w.max(1));
                    let height = height.clamp(1, p.h.max(1));
                    Rect::new(
                        p.x + (p.w - width) / 2,
                        p.y + (p.h - height) / 2,
                        width,
                        height,
                    )
                }
            });

            // A metadata/geometry update is not a new activation request. In
            // particular, a transient must not take the keyboard from a layer or lock.
            let parent_focused = parent.is_some_and(|p| Some(&p.obj) == self.focused.as_ref());
            let independent = w.parent.is_none() && keyboard_on_toplevel;

            if !w.override_redirect
                && !self.session.lock.locked()
                && self.surfaces[i].rect.is_none()
                && r.is_some()
                && (parent_focused || independent)
            {
                transient_focus = Some(self.surfaces[i].id);
            }

            let surf = &mut self.surfaces[i];
            surf.window.parent_id = parent_id;

            if r != surf.rect {
                if let Some(old) = surf.rect {
                    self.dirty.add(old);
                }

                if let Some(new) = r {
                    self.dirty.add(new);
                }

                surf.rect = r;
                surf.decoration.border = false;
                self.pointer.motion.invalidate_hit_cache();
            }
        }

        if transient_focus.is_some() {
            self.change_focus(transient_focus);
        }
    }

    /// Syncs urgency and frame extents and reports each window's state to the X side.
    fn collect_x_managed(&mut self, windows: &mut HashMap<u32, Window>) -> (u32, Vec<Managed>) {
        let mut focus = 0;
        let mut managed = Vec::new();

        for surf in &mut self.surfaces {
            let Some(id) = surf.x.window else { continue };
            let Some(w) = windows.get_mut(&id) else {
                continue;
            };

            if std::mem::take(&mut w.changed.urgent) {
                let focused = self.focused.as_ref() == Some(&surf.obj);

                self.shell
                    .activation
                    .set_urgent(surf.id, w.urgent && !focused);
                self.panel.dirty = true;
            }

            apply_extents(w, surf, &mut self.dirty);

            if surf.mapped
                && surf.rect.is_some()
                && !surf.x.override_redirect
                && Some(&surf.obj) == self.focused.as_ref()
            {
                focus = id;
            }

            let state = (surf.mapped && !surf.x.override_redirect).then(|| {
                let iconic = surf.x.transient_minimized || self.model.minimized(surf.id);
                (
                    iconic,
                    self.model.fullscreen(surf.id),
                    self.model.floating(surf.id),
                )
            });
            managed.push(Managed {
                window: id,
                content: surf.rect.map(|_| surf.content()),
                state,
            });
        }

        (focus, managed)
    }
}

/// Keep X constraints in the same physical units used by native floating
/// windows and drag limits. An Xwayland buffer commit must not reset them.
/// Index into `surfaces` of each X window, built once per pass: the first surface with a
/// window wins, as a front-to-back scan would. Placement leaves `x.window` and the order alone.
fn x_window_index(surfaces: &[Surface]) -> HashMap<u32, usize> {
    let mut index = HashMap::with_capacity(surfaces.len());

    for (i, surface) in surfaces.iter().enumerate() {
        if let Some(window) = surface.x.window {
            index.entry(window).or_insert(i);
        }
    }

    index
}

fn update_size(surface: &mut Surface, w: &Window, scale: crate::scale::Scale) -> bool {
    let preferred = w.preferred_size(scale);
    let mut limits = wm_core::floating::Limits::default();
    if let Some(size) = preferred
        && w.fixed_size()
    {
        limits.min = size;
        limits.max = size;
    }
    surface.window.limits = limits;
    surface.window.pending_limits = limits;
    std::mem::replace(&mut surface.x.preferred, preferred) != preferred
}

/// First sight of a mapped window: consume its startup token and fullscreen request.
fn first_map(
    window: &mut Window,
    panel: &mut crate::handlers::panel::Panel,
    surface: &Surface,
) -> Option<bool> {
    if !surface.x.override_redirect
        && let Some(token) = window.startup_id.take()
    {
        panel.launch_token_used(&token, surface.id, true, surface.window.app_id.as_deref());
    }

    window.requested_full.take()
}

/// Copies changed frame extents to the surface so its window
/// geometry (border, hit test, layout) excludes the client-drawn shadow, and
/// forces the X window to be configured again with the margins added.
fn apply_extents(window: &mut Window, surface: &mut Surface, dirty: &mut crate::render::Damage) {
    if !std::mem::take(&mut window.changed.extents) {
        return;
    }

    surface.x.extents = window.extents();
    window.rect = None;

    if surface.refresh_geometry()
        && let Some(rect) = surface.rect
    {
        dirty.add(rect);
    }
}
