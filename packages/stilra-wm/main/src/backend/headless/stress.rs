//! Numeric state at the headless dump barrier. Only the private stress fixture requests this
//! instead of pixels. Return indices into its allowlist, never titles, commands or typed input.

use crate::State;
use crate::handlers::session::session_lock::surface::SessionLockSurfaceState as _;
use std::collections::BTreeSet;
use std::io::{self, Write};
use wm_core::{config::Combo, keymap::Mods};

pub(super) fn write(out: &mut impl Write, state: &State, spec: &str) -> io::Result<()> {
    let (roles, keys) = spec
        .split_once('|')
        .ok_or_else(|| io::Error::other("stress spec"))?;
    let model = &state.model;
    let group = state
        .seat
        .keyboard_layouts
        .as_ref()
        .map_or(0, |layout| layout.group());
    writeln!(
        out,
        "scene {} {} {} {} {} {} {} {}",
        state.clock.seq,
        model.active_workspace() + 1,
        model.current().unwrap_or(0),
        group,
        state.lock_surface_id().unwrap_or(0),
        u8::from(state.capture.private),
        state.capture.sessions.len(),
        u8::from(stilra_trace::profile::enabled())
    )?;
    if state
        .capture
        .screenshot
        .as_ref()
        .is_some_and(|origin| !origin.is_gone())
    {
        writeln!(out, "capture 1")?;
    }
    for surface in state.surfaces.iter().filter(|s| s.mapped) {
        let id = surface.id;
        if let Some(workspace) = model.workspace_of(id)
            && let Some((_, r)) = model
                .workspace_windows(workspace)
                .find(|(window, _)| *window == id)
        {
            writeln!(
                out,
                "window {id} {} {} {} {} {} {} {}",
                workspace + 1,
                r.x,
                r.y,
                r.w,
                r.h,
                u8::from(model.floating(id)),
                u8::from(model.fullscreen(id))
            )?;
        }
        if surface.entered == 0 || !surface.rect.is_some_and(|r| r.w > 0 && r.h > 0) {
            continue;
        }
        if surface.popups.xdg.is_some() {
            writeln!(out, "popup {id}")?;
        }
        let name = if surface.layer_shell.role.is_some() {
            &surface.layer_shell.namespace
        } else {
            surface.window.app_id.as_deref().unwrap_or_default()
        };
        if name == "panel"
            && let Some(rect) = surface.rect
        {
            writeln!(out, "panel {}", rect.w)?;
        }
        if let Some(role) = roles.split(',').position(|role| role == name) {
            writeln!(out, "visible {role} {id} {}", surface.commit_generation)?;
        }
    }
    // Includes hard-coded defaults absent from the editable config (e.g. Alt+Tab).
    let binding = state.seat.binding();
    let mut unmatched: BTreeSet<_> = keys
        .split(',')
        .filter_map(|s| Combo::parse(s, binding))
        .collect();
    let mut extra = 0;
    for mask in 0..16 {
        let modifiers = Mods::from_xkb((mask & 1) | ((mask & 6) << 1) | ((mask & 8) << 3));
        for key in 0..state.seat.pressed.len() as u32 {
            let combo = Combo { modifiers, key };
            if state.seat.keys.action(binding, combo).is_some() && !unmatched.remove(&combo) {
                extra += 1;
            }
        }
    }
    writeln!(out, "bindings {} {extra}", unmatched.len())
}
