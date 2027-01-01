//! Pairs Xwayland surfaces with tracked X windows and places them: tiling, transients,
//! urgency, frame extents, class rules. The X side configures what this reports.

use crate::input::key_delivery::KeyDeliveryState as _;
use crate::output::output_scale::OutputScaleState as _;
use crate::render::effects::EffectsState as _;
use crate::state::access::AccessState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::window::WindowSurface as _;
use std::collections::HashMap;
use wayland_server::Resource;
use wayland_server::backend::ClientId;
use wm_xwayland::{Managed, Placement, Reconcile, Window};

mod floating;
use floating::XFloatingState;

use crate::scale::Scale;
use crate::state::{State, Surface};

pub(crate) trait XReconcileState {
    fn reconcile_x(&mut self, view: Reconcile<'_>) -> Placement;
}

impl XReconcileState for State {
    fn reconcile_x(&mut self, view: Reconcile<'_>) -> Placement {
        let windows = view.windows;
        let xscale = self.xscale();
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
}

trait XReconcileStateLocal {
    /// Pairs new Xwayland surfaces with their X windows and applies class, metadata and first-map requests. Returns whether a window mapped.
    fn pair_x_surfaces(
        &mut self,
        windows: &mut HashMap<u32, Window>,
        peer: &ClientId,
        resource_mask: u32,
        xscale: Scale,
    ) -> bool;

    /// Resolves parents and size hints; returns whether a hint changed geometry.
    fn update_x_parents(&mut self, windows: &mut HashMap<u32, Window>, xscale: Scale) -> bool;

    /// Syncs urgency and frame extents and reports each window's state to the X side.
    fn collect_x_managed(&mut self, windows: &mut HashMap<u32, Window>) -> (u32, Vec<Managed>);
}

impl XReconcileStateLocal for State {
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
