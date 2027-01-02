//! What a dump says about the clients and surfaces behind it.
use std::io::{self, Write};
use stilra_trace::profile::{self, json_string, resources};
use wayland_server::Resource;
use wm_capture::policy::Origin;
use wm_state::State;

/// Name the event-loop tokens the loop dispatches, so wakeup reports read as sources.
pub fn name_wakeups(
    loop_tokens: &[(u64, &'static str)],
    own: impl IntoIterator<Item = (u64, &'static str)>,
) {
    use stilra_sys::event::name_wakeup;

    for (token, name) in loop_tokens.iter().copied().chain(own) {
        name_wakeup(token, name);
    }
}

/// Publish live client pids so the resource sampler can cover them. Rate limited.
pub fn publish_clients(state: &State) {
    if !profile::enabled() {
        return;
    }

    thread_local! {
        static LAST: std::cell::Cell<(u64, usize)> = const { std::cell::Cell::new((0, 0)) };
    }

    let now = stilra_sys::time::monotonic_ns();
    let (stamp, count) = LAST.get();

    // An idle compositor runs no loop iterations, so republish when surfaces come or go.
    if now.saturating_sub(stamp) < 1_000_000_000 && count == state.surfaces.len() {
        return;
    }

    LAST.set((now, state.surfaces.len()));
    let mut pids: Vec<u32> = state
        .surfaces
        .iter()
        .filter_map(|surface| {
            if surface.x.window.is_some() && surface.x.pid != 0 {
                return Some(surface.x.pid);
            }

            surface.obj.client()?.get_data::<Origin>()?.pid
        })
        .collect();
    pids.sort_unstable();
    pids.dedup();
    resources::set_clients(&pids);
}

fn role(surface: &wm_state::Surface) -> String {
    if surface.lock.is_some() {
        "lock".into()
    } else if surface.layer_shell.role.is_some() {
        format!("layer:{}", surface.layer_shell.namespace)
    } else if surface.window.toplevel.is_some() {
        "toplevel".into()
    } else if surface.popups.xdg.is_some() || surface.popups.input_method.is_some() {
        "popup".into()
    } else if surface.sub.is_some() {
        "subsurface".into()
    } else if surface.image.cursor_pixels.is_some() {
        "cursor".into()
    } else {
        "other".into()
    }
}

fn optional(out: &mut impl Write, value: Option<u64>) -> io::Result<()> {
    match value {
        Some(value) => write!(out, "{value}"),
        None => out.write_all(b"null"),
    }
}

/// Surface id to client type: the app id, else the owning executable, else the role.
pub fn client_types(state: &State) -> std::collections::BTreeMap<u64, String> {
    state
        .surfaces
        .iter()
        .map(|surface| {
            let exe = surface
                .obj
                .client()
                .and_then(|client| client.get_data::<Origin>().map(|origin| origin.exe.clone()))
                .and_then(|exe| exe.rsplit('/').next().map(str::to_owned))
                .filter(|name| !name.is_empty());
            let app_id = surface
                .window
                .app_id
                .clone()
                .filter(|name| !name.is_empty());

            (
                u64::from(surface.id),
                app_id.or(exe).unwrap_or_else(|| role(surface)),
            )
        })
        .collect()
}

/// `surfaces.identity.json`: no titles, only role, app id and owning process.
pub fn identities(out: &mut impl Write, state: &State) -> io::Result<()> {
    out.write_all(br#"{"surfaces":["#)?;

    for (index, surface) in state.surfaces.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        let origin = surface.obj.client().and_then(|client| {
            client
                .get_data::<Origin>()
                .map(|o| (o.pid, o.process_start_ticks, o.exe.clone()))
        });
        let (pid, ticks, exe) = origin.unwrap_or_default();

        let pid = if surface.x.window.is_some() && surface.x.pid != 0 {
            Some(surface.x.pid)
        } else {
            pid
        };
        write!(out, r#"{{"id":{},"app_id":"#, surface.id)?;
        let app_id = surface
            .window
            .app_id
            .as_deref()
            .filter(|name| !name.is_empty());

        match app_id {
            Some(name) => json_string(out, name)?,
            None => out.write_all(b"null")?,
        }

        out.write_all(br#","role":"#)?;
        json_string(out, &role(surface))?;
        out.write_all(br#","pid":"#)?;
        optional(out, pid.map(u64::from))?;
        out.write_all(br#","exe":"#)?;
        let base = exe.rsplit('/').next().filter(|name| !name.is_empty());

        match base {
            Some(name) => json_string(out, name)?,
            None => out.write_all(b"null")?,
        }

        out.write_all(br#","process_start_ticks":"#)?;
        optional(out, ticks)?;
        out.write_all(b"}")?;
    }

    out.write_all(b"]}\n")
}
