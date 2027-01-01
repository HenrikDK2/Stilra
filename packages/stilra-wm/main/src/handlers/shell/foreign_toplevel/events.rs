use crate::output::outputs::output_id;
use crate::state::output_bit;
use crate::state::{State, Surface};
use crate::window_management::window::WindowState as _;
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1 as wlr_handle;
use wayland_server::Resource;
use wayland_server::protocol::wl_output::WlOutput;
use wm_shell_model::foreign_toplevel::{Entry, Handle, Key, WlrHandle};

/// Whether a surface is a window the lists show.
pub(super) fn listed(surface: &Surface) -> bool {
    surface.mapped
        && (surface.window.toplevel.is_some()
            || surface.x.window.is_some() && !surface.x.override_redirect)
}

pub(super) fn update_entry(
    entry: &mut Entry,
    surface: &Surface,
    state: &State,
    parent: Option<(Key, Option<WlrHandle>)>,
) {
    if !entry.alive() {
        return;
    }

    let mut changed = entry.initial;

    let title = wm_core::text::clamp(&surface.window.title);

    if entry.initial || entry.title != title {
        title.clone_into(&mut entry.title);

        match &entry.handle {
            Handle::Ext(h) => h.title(entry.title.clone()),
            Handle::Wlr(h) => h.title(entry.title.clone()),
        }

        changed = true;
    }

    let app_id = wm_core::text::clamp(surface.window.app_id.as_deref().unwrap_or_default());

    if entry.initial || entry.app_id != app_id {
        app_id.clone_into(&mut entry.app_id);

        match &entry.handle {
            Handle::Ext(h) => h.app_id(entry.app_id.clone()),
            Handle::Wlr(h) => h.app_id(entry.app_id.clone()),
        }

        changed = true;
    }

    if let Handle::Wlr(handle) = &entry.handle {
        use wlr_handle::State::{Activated, Fullscreen, Maximized, Minimized};
        let full = state.model.fullscreen(surface.id);
        let flags = [
            (Activated, state.focused.as_ref() == Some(&surface.obj)),
            (Fullscreen, full && handle.version() >= 2),
            (Minimized, state.minimized(surface)),
            (
                Maximized,
                !full && !surface.window.prefer_size && state.model.tiled(surface.id),
            ),
        ];
        let mask = flags
            .iter()
            .filter(|(_, enabled)| *enabled)
            .fold(0, |mask, (flag, _)| mask | (1 << *flag as u32));
        if entry.initial || entry.states != mask {
            handle.state(
                flags
                    .into_iter()
                    .filter(|(_, enabled)| *enabled)
                    .flat_map(|(flag, _)| (flag as u32).to_ne_bytes())
                    .collect(),
            );
            entry.states = mask;
            changed = true;
        }

        changed |= sync_outputs(
            handle,
            &mut entry.outputs,
            surface.entered,
            &state.displays.wl,
        );

        let parent_key = parent.as_ref().map(|(key, _)| *key);

        if handle.version() >= 3 && (entry.initial || entry.parent != parent_key) {
            handle.parent(parent.as_ref().and_then(|(_, handle)| handle.as_ref()));
            entry.parent = parent_key;
            changed = true;
        }
    }

    if changed {
        match &entry.handle {
            Handle::Wlr(h) => h.done(),
            Handle::Ext(h) => h.done(),
        }
    }

    entry.initial = false;
}

fn sync_outputs(
    handle: &WlrHandle,
    outputs: &mut Vec<WlOutput>,
    entered: u32,
    available: &[WlOutput],
) -> bool {
    let mut changed = false;
    outputs.retain(|output| {
        if !output.is_alive() {
            return false;
        }

        // The window left this output (or is hidden).
        if entered & output_bit(output_id(output)) == 0 {
            handle.output_leave(output);
            changed = true;
            return false;
        }

        true
    });

    // Hidden windows still leave previous outputs, but cannot enter new ones.
    if entered != 0 {
        let client = handle.id();
        for output in available {
            if output.id().same_client_as(&client)
                && output.is_alive()
                && entered & output_bit(output_id(output)) != 0
                // perf-ok: small bounded `outputs`; linear scan beats building an index
                && !outputs.contains(output)
            {
                handle.output_enter(output);
                outputs.push(output.clone());
                changed = true;
            }
        }
    }

    changed
}
