//! `wp_security_context_manager_v1`: sandbox launchers hand wm a listening
//! socket; clients that connect through it are sandboxed and never see the
//! session-wide globals (`restricted!` in `macros.rs`): screen capture,
//! data-control, virtual input, input methods, workspace and window lists,
//! shell roles (layer shell) and wm's private protocols.
//!
//! The listener lives until its close fd hangs up, then it is dropped.
use crate::State;
use crate::user_data::Data;
use std::{
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixListener,
    },
    sync::{Arc, Mutex},
};
use wayland_protocols::wp::security_context::v1::server::{
    wp_security_context_manager_v1 as manager, wp_security_context_v1 as context,
};
use wayland_server::{Client, DisplayHandle, Resource};
use wm_capture_ops::policy::{Origin, Sandbox};
use wm_shell_model::listeners::Listener;
use wm_trace_model::{Event, protocol::ProtocolEvent};

/// First poll token of the listeners; each takes two (listener, close fd).
pub const BASE: u64 = 1 << 61;

/// Whether `client` may see the session-wide globals.
pub fn unrestricted(client: &Client) -> bool {
    client
        .get_data::<Origin>()
        .is_none_or(|origin| origin.sandbox().is_none())
}

/// What a context collects before `commit`.
#[derive(Default)]
pub struct Pending {
    pub sockets: Option<(OwnedFd, OwnedFd)>,
    pub engine: Option<String>,
    pub app_id: Option<String>,
    pub instance_id: Option<String>,
    pub committed: bool,
}

unbound!(std::sync::Mutex<Pending>);

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpSecurityContextManagerV1, _>(1, Data(()));
}

restricted!(manager::WpSecurityContextManagerV1);

requests!(
    manager::WpSecurityContextManagerV1,
    Data<()>,
    |_state, object, req, _data, init| {
        if let manager::Request::CreateListener {
            id,
            listen_fd,
            close_fd,
        } = req
        {
            if !stilra_sys_net::socket::is_unix_listener(&listen_fd).unwrap_or(false) {
                init.init(id, Data(Mutex::new(Pending::default())));
                object.post_error(manager::Error::InvalidListenFd, "invalid listening socket");
                return;
            }

            let pending = Pending {
                sockets: Some((listen_fd, close_fd)),
                ..Pending::default()
            };

            init.init(id, Data(Mutex::new(pending)));
        }
    }
);

requests!(
    context::WpSecurityContextV1,
    Data<Mutex<Pending>>,
    |state, object, req, data, _init| {
        let mut pending = data.lock().unwrap_or_else(|e| e.into_inner());

        if matches!(req, context::Request::Destroy) {
            return;
        }

        if pending.committed {
            object.post_error(context::Error::AlreadyUsed, "context already committed");
            return;
        }

        let (slot, value) = match req {
            context::Request::SetSandboxEngine { name } => (&mut pending.engine, name),
            context::Request::SetAppId { app_id } => (&mut pending.app_id, app_id),
            context::Request::SetInstanceId { instance_id } => {
                (&mut pending.instance_id, instance_id)
            }
            context::Request::Commit => {
                pending.committed = true;
                listen_sandboxed(state, &mut pending);
                return;
            }
            _ => return,
        };

        if slot.is_some() {
            object.post_error(context::Error::AlreadySet, "metadata already set");
        } else {
            *slot = Some(value);
        }
    }
);

/// The metadata `pending` collected; what was not set is empty.
pub fn sandbox(pending: &mut Pending) -> Sandbox {
    Sandbox {
        engine: pending.engine.take().unwrap_or_default(),
        app_id: pending.app_id.take().unwrap_or_default(),
        instance_id: pending.instance_id.take().unwrap_or_default(),
    }
}

/// Starts accepting clients on the committed socket.
pub fn listen_sandboxed(state: &mut State, pending: &mut Pending) {
    let Some((listen, close)) = pending.sockets.take() else {
        return;
    };

    if !stilra_sys_net::socket::is_unix_listener(&listen).unwrap_or(false) {
        return;
    }

    let socket = UnixListener::from(listen);
    let token = BASE + state.shell.security.next * 2;
    if socket.set_nonblocking(true).is_err()
        || state.sync.poll.watch(socket.as_fd(), token).is_err()
    {
        return;
    }

    if state.sync.poll.watch(close.as_fd(), token + 1).is_err() {
        unwatch(state, &socket);
        return;
    }

    state.shell.security.next += 1;
    let sandbox = Arc::new(sandbox(pending));
    state
        .trace
        .push(Event::Protocol(ProtocolEvent::SecurityContext {
            label: sandbox.label(),
            listening: true,
        }));
    state.shell.security.active.push(Listener {
        token,
        socket,
        close,
        sandbox,
    });
}

/// Drops one of a listener's poll watches; a failure leaves only a dead watch, so it is logged.
fn unwatch(state: &State, source: &impl AsFd) {
    if let Err(error) = state.sync.poll.unwatch(source.as_fd()) {
        stilra_log::warn!("security", "Cannot drop a listener watch: {error}");
    }
}

fn stop_sandbox_listener(state: &mut State, index: usize) {
    let listener = state.shell.security.active.remove(index);
    unwatch(state, &listener.socket);
    unwatch(state, &listener.close);
    state
        .trace
        .push(Event::Protocol(ProtocolEvent::SecurityContext {
            label: listener.sandbox.label(),
            listening: false,
        }));
}

/// A listener socket has clients waiting, or its close fd hung up.
pub fn security_ready(
    state: &mut State,
    token: u64,
    handle: &mut DisplayHandle,
) -> std::io::Result<()> {
    let listener_token = token & !1;
    let Some(index) = state
        .shell
        .security
        .active
        .iter()
        .position(|listener| listener.token == listener_token)
    else {
        return Ok(());
    };

    if token & 1 == 1 {
        stop_sandbox_listener(state, index);
        return Ok(());
    }

    let listener = &state.shell.security.active[index];

    loop {
        match listener.socket.accept() {
            Ok((stream, _)) => {
                let origin =
                    Origin::new(&stream, &state.consent.policy).sandboxed(listener.sandbox.clone());
                if let Err(error) = handle.insert_client(stream, Arc::new(origin)) {
                    stilra_log::warn!("security", "Cannot add sandboxed client: {error}");
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) if stilra_sys::file_limit::exhausted(&error) => {
                // Client-reachable: drop the queued connection so the listener stops
                // reporting readiness, and keep the compositor.
                match stilra_sys::file_limit::shed(|| listener.socket.accept()) {
                    Ok(true) => stilra_log::warn!("security", "Out of descriptors: {error}"),
                    Ok(false) => {}
                    Err(_) => return Ok(()),
                }
            }
            Err(error) => {
                stilra_log::warn!("security", "Cannot accept sandboxed client: {error}");
                stop_sandbox_listener(state, index);
                return Ok(());
            }
        }
    }
}
