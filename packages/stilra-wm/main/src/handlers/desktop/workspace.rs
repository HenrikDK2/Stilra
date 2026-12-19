use crate::handlers::*;
use wayland_protocols::ext::workspace::v1::server::{
    ext_workspace_group_handle_v1 as group, ext_workspace_handle_v1 as space,
    ext_workspace_manager_v1 as manager,
};

use wm_core::action::Action;

type Manager = manager::ExtWorkspaceManagerV1;
type Group = group::ExtWorkspaceGroupHandleV1;
type Space = space::ExtWorkspaceHandleV1;

pub(super) struct Subscription {
    manager: Manager,
    groups: Vec<OutputGroup>,
    handles: Vec<Workspace>,
    pending: Option<usize>,
}

struct OutputGroup {
    id: u32,
    handle: Group,
    outputs: Vec<wl_output::WlOutput>,
}

struct Workspace {
    handle: Space,
    flags: space::State,
    output: u32,
}

fn flags(state: &State, index: usize) -> space::State {
    if state.model.monitor_of_workspace(index).is_some() {
        space::State::Active
    } else if state.model.workspace_windows(index).len() == 0 {
        space::State::Hidden
    } else {
        space::State::empty()
    }
}

impl Subscription {
    pub(super) fn output_enter(&mut self, out: &wl_output::WlOutput) {
        if let Some(group) = self.groups.iter_mut().find(|group| {
            group.id == crate::handlers::output::output_id(out)
                && group.handle.is_alive()
                && group.handle.id().same_client_as(&out.id())
        }) {
            group.handle.output_enter(out);
            group.outputs.push(out.clone());
            self.manager.done();
        }
    }

    fn add_group(&mut self, dh: &DisplayHandle, id: u32, outputs: &[wl_output::WlOutput]) -> bool {
        if self.groups.iter().any(|group| group.id == id) {
            return false;
        }

        let Some(client) = self.manager.client() else {
            return false;
        };

        let Ok(handle) = client.create_resource::<Group, _, State>(dh, 1, ()) else {
            return false;
        };

        self.manager.workspace_group(&handle);
        handle.capabilities(group::GroupCapabilities::empty());

        let outputs = outputs
            .iter()
            .filter(|out| {
                out.is_alive()
                    && crate::handlers::output::output_id(out) == id
                    && handle.id().same_client_as(&out.id())
            })
            .cloned()
            .collect::<Vec<_>>();

        for out in &outputs {
            handle.output_enter(out);
        }

        self.groups.push(OutputGroup {
            id,
            handle,
            outputs,
        });

        true
    }

    fn update(&mut self, dh: &DisplayHandle, state: &State) -> bool {
        let mut changed = false;

        for output in &state.outputs {
            changed |= self.add_group(dh, output.id, &state.wl_outputs);
        }

        for (index, workspace) in self.handles.iter_mut().enumerate() {
            if !workspace.handle.is_alive() {
                continue;
            }

            let current = flags(state, index);

            if workspace.flags != current {
                workspace.handle.state(current);
                workspace.flags = current;
                changed = true;
            }

            let Some(fallback) = state.outputs.first().map(|output| output.id) else {
                continue;
            };
            let output = state.model.monitor_of_workspace(index).map_or_else(
                || {
                    state
                        .output_by_id(workspace.output)
                        .map_or(fallback, |output| output.id)
                },
                |monitor| {
                    state
                        .outputs
                        .get(monitor)
                        .map_or(fallback, |output| output.id)
                },
            );

            if workspace.output == output {
                continue;
            }

            let group = |id| {
                // perf-ok: small bounded `groups`; linear scan beats building an index
                self.groups
                    .iter()
                    .find(|group| group.id == id && group.handle.is_alive())
            };

            if let Some(old) = group(workspace.output) {
                old.handle.workspace_leave(&workspace.handle);
            }

            if let Some(new) = group(output) {
                new.handle.workspace_enter(&workspace.handle);
            }

            workspace.output = output;
            changed = true;
        }

        self.groups.retain(|group| {
            if state.output_by_id(group.id).is_some() {
                return true;
            }

            if group.handle.is_alive() {
                for out in group.outputs.iter().filter(|out| out.is_alive()) {
                    group.handle.output_leave(out);
                }

                group.handle.removed();
                changed = true;
            }

            false
        });

        changed
    }
}

impl State {
    pub(crate) fn sync_workspace_groups(&mut self, dh: &DisplayHandle) {
        let mut subscriptions = std::mem::take(&mut self.panel.groups);

        for sub in &mut subscriptions {
            if sub.update(dh, self) {
                sub.manager.done();
            }
        }

        self.panel.groups = subscriptions;
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, Manager, _>(1, ());
}

impl GlobalDispatch<Manager, ()> for State {
    fn can_view(client: Client, _: &()) -> bool {
        crate::handlers::session::security_context::unrestricted(&client)
    }

    fn bind(
        state: &mut State,
        dh: &DisplayHandle,
        client: &Client,
        new: New<Manager>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        let manager = init.init(new, ());
        let mut sub = Subscription {
            manager: manager.clone(),
            groups: Vec::with_capacity(state.outputs.len()),
            handles: Vec::with_capacity(10),
            pending: None,
        };

        let capabilities = if crate::handlers::desktop::panel::is_trusted_panel(state, client) {
            space::WorkspaceCapabilities::Activate
        } else {
            space::WorkspaceCapabilities::empty()
        };

        for i in 0..10 {
            let Ok(handle) = client.create_resource::<Space, _, State>(dh, 1, (manager.clone(), i))
            else {
                return;
            };
            manager.workspace(&handle);
            handle.name((i + 1).to_string());
            handle.coordinates((i as u32).to_ne_bytes().to_vec());
            handle.capabilities(capabilities);
            let flags = flags(state, i);
            handle.state(flags);
            sub.handles.push(Workspace {
                handle,
                flags,
                output: 0,
            });
        }

        sub.update(dh, state);
        manager.done();
        state.panel.groups.push(sub);
    }
}

requests!(group::ExtWorkspaceGroupHandleV1);
requests!(
    space::ExtWorkspaceHandleV1,
    (Manager, usize),
    |state, obj, req, data, _init| {
        if matches!(req, space::Request::Activate)
            && !state.session_lock.locked()
            && obj.client().is_some_and(|client| {
                crate::handlers::desktop::panel::is_trusted_panel(state, &client)
            })
            && let Some(sub) = state
                .panel
                .groups
                .iter_mut()
                .find(|sub| sub.manager == data.0)
        {
            sub.pending = Some(data.1);
        }
    }
);
impl Dispatch<Manager, ()> for State {
    fn request(
        state: &mut State,
        client: &Client,
        obj: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match req {
            manager::Request::Commit => {
                let pending = state
                    .panel
                    .groups
                    .iter_mut()
                    .find(|sub| sub.manager == *obj)
                    .and_then(|sub| sub.pending.take());

                if let Some(i) = pending
                    && !state.session_lock.locked()
                    && crate::handlers::desktop::panel::is_trusted_panel(state, client)
                {
                    state
                        .trace
                        .push(crate::trace::Event::Action(Action::Workspace(i).name()));
                    state.focus_by_pointer();
                    state.execute(Action::Workspace(i));
                    state.focus_by_other();
                }
            }
            manager::Request::Stop => {
                state.panel.groups.retain(|sub| sub.manager != *obj);
                obj.finished();
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut State, _: wayland_server::backend::ClientId, obj: &Manager, _: &()) {
        state.panel.groups.retain(|sub| sub.manager != *obj);
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use crate::testing::{PassHarness, peer};
    use std::collections::BTreeMap;
    use stilra_wlclient::noop_core;
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols::ext::{
        session_lock::v1::client::{
            ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
            ext_session_lock_v1::ExtSessionLockV1 as Lock,
        },
        workspace::v1::client::{
            ext_workspace_group_handle_v1::ExtWorkspaceGroupHandleV1 as ClientGroup,
            ext_workspace_handle_v1::{self as client_space, ExtWorkspaceHandleV1 as ClientSpace},
            ext_workspace_manager_v1::{
                self as client_manager, ExtWorkspaceManagerV1 as ClientManager,
            },
        },
    };
    use wm_core::{config::Config, keymap::Mods};

    #[derive(Default)]
    struct Probe {
        globals: BTreeMap<String, u32>,
        handles: Vec<ClientSpace>,
        capabilities: Vec<client_space::WorkspaceCapabilities>,
    }

    peer::record_globals!(Probe);
    noop_core!(Probe: ClientGroup, LockManager, Lock);

    impl Dispatch<ClientManager, ()> for Probe {
        fn event(
            state: &mut Self,
            _: &ClientManager,
            event: client_manager::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let client_manager::Event::Workspace { workspace } = event {
                state.handles.push(workspace);
            }
        }

        wayland_client::event_created_child!(Probe, ClientManager, [
            client_manager::EVT_WORKSPACE_GROUP_OPCODE => (ClientGroup, ()),
            client_manager::EVT_WORKSPACE_OPCODE => (ClientSpace, ()),
        ]);
    }

    impl Dispatch<ClientSpace, ()> for Probe {
        fn event(
            state: &mut Self,
            _: &ClientSpace,
            event: client_space::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let client_space::Event::Capabilities {
                capabilities: wayland_client::WEnum::Value(caps),
            } = event
            {
                state.capabilities.push(caps);
            }
        }
    }

    #[stilra_unit::test]
    fn untrusted_client_and_locked_panel_cannot_switch_workspace() {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        let mut client = peer::Peer::<Probe>::new(stream);
        let mut pump = |c: &mut peer::Peer<Probe>, s: &mut State| {
            c.dispatch();
            display.dispatch_clients(s).unwrap();
            display.flush_clients().unwrap();
            c.dispatch();
        };
        pump(&mut client, &mut state);

        // 1) Untrusted client sees no Activate capability and cannot switch workspaces.
        let mgr: ClientManager = client.bind_default();
        pump(&mut client, &mut state);
        assert_eq!(client.probe.handles.len(), 10);
        assert!(
            client
                .probe
                .capabilities
                .iter()
                .all(|caps| !caps.contains(client_space::WorkspaceCapabilities::Activate)),
            "untrusted client must not receive Activate capability"
        );

        client.probe.handles[2].activate();
        mgr.commit();
        pump(&mut client, &mut state);
        assert_eq!(
            state.model.active_workspace(),
            0,
            "untrusted client must not switch workspace"
        );

        // 2) Trusted panel receives Activate capability and can switch while unlocked.
        let path = std::env::current_exe().unwrap();
        let config = Config::parse(
            &format!("app {} {{\n panel-control = allow\n}}\n", path.display()),
            Mods::SUPER,
        )
        .unwrap();
        state.apply_apps(config.apps, Default::default());

        client.probe.handles.clear();
        client.probe.capabilities.clear();
        let trusted_mgr: ClientManager = client.bind_default();
        pump(&mut client, &mut state);
        assert!(
            client
                .probe
                .capabilities
                .iter()
                .all(|caps| caps.contains(client_space::WorkspaceCapabilities::Activate)),
            "trusted panel must receive Activate capability"
        );

        client.probe.handles[2].activate();
        trusted_mgr.commit();
        pump(&mut client, &mut state);
        assert_eq!(state.model.active_workspace(), 2);

        // 3) Even a trusted panel cannot switch workspaces while locked — including
        //    an Activate queued before lock and committed while locked.
        client.probe.handles[3].activate();
        pump(&mut client, &mut state);
        let _lock = client
            .bind_default::<LockManager>()
            .lock(&client.queue.handle(), ());
        pump(&mut client, &mut state);
        assert!(state.session_lock.locked());

        trusted_mgr.commit();
        pump(&mut client, &mut state);
        assert_eq!(
            state.model.active_workspace(),
            2,
            "workspace activation must be ignored while locked"
        );
    }
}
