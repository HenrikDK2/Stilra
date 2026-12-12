//! Pairs Xwayland surfaces with tracked X windows and places them: tiling, transients,
//! urgency, frame extents, class rules. The X side configures what this reports.

use wayland_server::Resource;
use wm_core::layout::Rect;
use wm_xwayland::{Managed, Placement, Reconcile, Window};

use crate::state::{State, Surface};

impl State {
    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    pub(super) fn reconcile_x(&mut self, view: Reconcile<'_>) -> Placement {
        let s = self;
        let windows = view.windows;
        let mut mapped = false;
        let bounds = s.bounds();
        let xscale = s.xscale();

        for surf in &mut s.surfaces {
            if surf.x.window.is_none()
                && surf.x.client.as_ref() == Some(view.peer)
                && let Some((&id, w)) = windows.iter_mut().find(|(_, w)| {
                    (w.serial.is_some() && w.serial == surf.x.serial)
                        || w.legacy == Some(surf.obj.id().protocol_id())
                })
            {
                surf.x.window = Some(id);
                surf.x.pid = w.pid;
                w.titles.current().clone_into(&mut surf.title);
                surf.app_id = std::str::from_utf8(&w.class)
                    .ok()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned);
                surf.x.owner = id & !view.resource_mask;
                crate::profile::surfaces::xwayland_identity(surf);
                surf.x.override_redirect = w.override_redirect;
                // Only transients and unmanaged popups bypass the desktop.
                // Independent dialogs still own a workspace and can go fullscreen.
                surf.x.floating = w.override_redirect || w.parent.is_some();
                update_size(surf, w, xscale);
                w.class_changed = true;
                s.x.events.reserve(16);
                s.x.focus.reserve();

                if surf.mapped && !surf.x.floating {
                    surf.map_window(&mut s.model, &s.apps, bounds, &mut s.trace);
                    mapped = true;
                }

                if surf.mapped && !surf.x.override_redirect {
                    s.trace
                        .push(crate::trace::Event::Number("map", surf.id.into()));
                    mapped = true;
                }
            }

            let Some(w) = surf.x.window.and_then(|id| windows.get_mut(&id)) else {
                continue;
            };
            // Apply all class replies before consulting placement rules for
            // size hints delivered in the same X event batch.
            if std::mem::take(&mut w.class_changed) {
                s.panel.dirty = true;
                surf.app_id = std::str::from_utf8(&w.class).ok().map(str::to_owned);
                surf.settings = s.window.resolve(&s.apps, surf.app_id.as_deref());
                surf.set_outline(s.outline);
                surf.pass_combos.clear();

                if s.x.keys == crate::xwayland::Keys::Rules
                    && let Ok(class) = std::str::from_utf8(&w.class)
                {
                    surf.pass_combos.extend(
                        s.seat
                            .keys
                            .pass
                            .iter()
                            .filter(|r| r.matches(class))
                            .map(|r| r.combo),
                    );
                    surf.pass_combos.sort_unstable();
                    surf.pass_combos.dedup();
                }
            }

            if surf.mapped
                && let Some(on) = first_map(w, &mut s.panel, surf)
            {
                s.model.set_fullscreen(surf.id, on);
                mapped = true;
            }
        }

        // The parent and property replies may follow surface pairing.
        let mut geometry_changed = false;
        for i in 0..s.surfaces.len() {
            let Some(w) = s.surfaces[i].x.window.and_then(|id| windows.get(&id)) else {
                continue;
            };
            if s.surfaces[i].x.floating {
                continue;
            }
            let parent = w.parent.and_then(|id| {
                s.surfaces
                    .iter()
                    .find(|p| p.x.window == Some(id))
                    .map(|p| p.id)
            });
            let surf = &mut s.surfaces[i];
            let parent_changed = surf.parent_id != parent;
            surf.parent_id = parent;
            let resized = update_size(surf, w, xscale);
            if (resized || parent_changed)
                && let Some(size) = surf.x.preferred
            {
                geometry_changed |= surf.float_from_hint(&mut s.model, &s.apps, &mut s.trace)
                    || s.model.resize_from_hint(surf.id, size, surf.border_width());
            }
        }

        if mapped {
            s.arrange();
        } else if geometry_changed {
            s.arrange_after_hint();
        }

        let mut transient_focus = None;
        let keyboard_on_toplevel = s.focused.as_ref().is_none_or(|focused| {
            s.surfaces
                .iter()
                .any(|surface| &surface.obj == focused && Some(surface.id) == s.model.current())
        });

        for i in 0..s.surfaces.len() {
            if !s.surfaces[i].mapped || !s.surfaces[i].x.floating {
                continue;
            }

            let Some(w) = s.surfaces[i].x.window.and_then(|id| windows.get(&id)) else {
                continue;
            };

            let parent = w
                .parent
                .and_then(|id| s.surfaces.iter().find(|p| p.x.window == Some(id)));
            let parent_id = parent.map(|surface| surface.id);

            let base = if s.session_lock.locked() || s.surfaces[i].x.transient_minimized {
                None
            } else {
                parent.map_or_else(|| Some(s.bounds()), |p| p.rect)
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
            let parent_focused = parent.is_some_and(|p| Some(&p.obj) == s.focused.as_ref());
            let independent = w.parent.is_none() && keyboard_on_toplevel;

            if !w.override_redirect
                && !s.session_lock.locked()
                && s.surfaces[i].rect.is_none()
                && r.is_some()
                && (parent_focused || independent)
            {
                transient_focus = Some(s.surfaces[i].id);
            }

            let surf = &mut s.surfaces[i];
            surf.parent_id = parent_id;

            if r != surf.rect {
                if let Some(old) = surf.rect {
                    s.dirty.add(old);
                }

                if let Some(new) = r {
                    s.dirty.add(new);
                }

                surf.rect = r;
                surf.border = false;
            }
        }

        if transient_focus.is_some() {
            s.change_focus(transient_focus);
        }

        let mut focus = 0;
        let mut managed = Vec::new();

        for surf in &mut s.surfaces {
            let Some(id) = surf.x.window else { continue };
            let Some(w) = windows.get_mut(&id) else {
                continue;
            };

            if std::mem::take(&mut w.urgent_changed) {
                let focused = s.focused.as_ref() == Some(&surf.obj);

                s.activation.set_urgent(surf.id, w.urgent && !focused);
                s.panel.dirty = true;
            }

            apply_extents(w, surf, &mut s.dirty);

            if surf.mapped
                && surf.rect.is_some()
                && !surf.x.override_redirect
                && Some(&surf.obj) == s.focused.as_ref()
            {
                focus = id;
            }

            let state = (surf.mapped && !surf.x.override_redirect).then(|| {
                let iconic = surf.x.transient_minimized || s.model.minimized(surf.id);
                (
                    iconic,
                    s.model.fullscreen(surf.id),
                    s.model.floating(surf.id),
                )
            });
            managed.push(Managed {
                window: id,
                content: surf.rect.map(|_| surf.content()),
                state,
            });
        }

        if focus == 0 && s.x.focus.window.is_some() {
            s.x.focus.change(None);
        }

        s.resolve_effects();
        s.foreign.changed();

        Placement { focus, managed }
    }
}

/// Keep X constraints in the same physical units used by native floating
/// windows and drag limits. An Xwayland buffer commit must not reset them.
fn update_size(surface: &mut Surface, w: &Window, scale: crate::scale::Scale) -> bool {
    let preferred = w.preferred_size(scale);
    let mut limits = wm_core::floating::Limits::default();
    if let Some(size) = preferred
        && w.fixed_size()
    {
        limits.min = size;
        limits.max = size;
    }
    surface.limits = limits;
    surface.pending_limits = limits;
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
        panel.launch_token_used(&token, surface.id, true, surface.app_id.as_deref());
    }

    window.requested_full.take()
}

/// Copies changed frame extents to the surface so its window
/// geometry (border, hit test, layout) excludes the client-drawn shadow, and
/// forces the X window to be configured again with the margins added.
fn apply_extents(window: &mut Window, surface: &mut Surface, dirty: &mut crate::render::Damage) {
    if !std::mem::take(&mut window.extents_changed) {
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
