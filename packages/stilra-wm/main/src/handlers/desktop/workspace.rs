use crate::handlers::*;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::user_data::Data;
use wayland_protocols::ext::workspace::v1::server::ext_workspace_group_handle_v1 as group;
use wayland_protocols::ext::workspace::v1::server::ext_workspace_handle_v1 as space;
use wayland_protocols::ext::workspace::v1::server::ext_workspace_manager_v1 as manager;

use wm_core::action::Action;
use wm_shell_model::workspace::Activation;
use wm_shell_model::workspace::Group;
use wm_shell_model::workspace::Manager;
use wm_shell_model::workspace::OutputGroup;
use wm_shell_model::workspace::Space;
use wm_shell_model::workspace::Subscription;
use wm_shell_model::workspace::Workspace;

fn flags(state: &State, index: usize) -> space::State {
    if state.model.monitor_of_workspace(index).is_some() {
        space::State::Active
    } else if state.model.workspace_windows(index).len() == 0 {
        space::State::Hidden
    } else {
        space::State::empty()
    }
}

pub(super) trait Announce {
    fn output_enter(&mut self, out: &wl_output::WlOutput);
    fn add_group(&mut self, dh: &DisplayHandle, id: u32, outputs: &[wl_output::WlOutput]) -> bool;
    fn update(&mut self, dh: &DisplayHandle, state: &State) -> bool;
}

impl Announce for Subscription {
    fn output_enter(&mut self, out: &wl_output::WlOutput) {
        if let Some(group) = self.groups.iter_mut().find(|group| {
            group.id == crate::output::outputs::output_id(out)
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

        let Ok(handle) = client.create_resource::<Group, _, State>(dh, 1, Data(())) else {
            return false;
        };

        self.manager.workspace_group(&handle);
        handle.capabilities(group::GroupCapabilities::empty());

        let outputs = outputs
            .iter()
            .filter(|out| {
                out.is_alive()
                    && crate::output::outputs::output_id(out) == id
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
            changed |= self.add_group(dh, output.id, &state.displays.wl);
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

pub(crate) trait WorkspaceState {
    fn sync_workspace_groups(&mut self, dh: &DisplayHandle);
}

impl WorkspaceState for State {
    fn sync_workspace_groups(&mut self, dh: &DisplayHandle) {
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
    display.create_global::<State, Manager, _>(1, Data(()));
}

impl GlobalDispatch<Manager, Data<()>> for State {
    fn can_view(client: Client, _: &Data<()>) -> bool {
        crate::handlers::session::security_context::unrestricted(&client)
    }

    fn bind(
        state: &mut State,
        dh: &DisplayHandle,
        client: &Client,
        new: New<Manager>,
        _: &Data<()>,
        init: &mut DataInit<'_, State>,
    ) {
        let manager = init.init(new, Data(()));
        let mut sub = Subscription {
            manager: manager.clone(),
            groups: Vec::with_capacity(state.outputs.len()),
            handles: Vec::with_capacity(10),
            pending: Activation::default(),
        };

        let capabilities = if crate::handlers::desktop::panel::is_trusted_panel(state, client) {
            space::WorkspaceCapabilities::Activate | space::WorkspaceCapabilities::Assign
        } else {
            space::WorkspaceCapabilities::empty()
        };

        for i in 0..10 {
            let Ok(handle) =
                client.create_resource::<Space, _, State>(dh, 1, Data((manager.clone(), i)))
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
    Data<(Manager, usize)>,
    |state, obj, req, data, _init| {
        if matches!(
            req,
            space::Request::Activate | space::Request::Assign { .. }
        ) && !state.session.lock.locked()
            && obj.client().is_some_and(|client| {
                crate::handlers::desktop::panel::is_trusted_panel(state, &client)
            })
            && let Some(sub) = state
                .panel
                .groups
                .iter_mut()
                .find(|sub| sub.manager == data.0.0)
        {
            if let space::Request::Assign { workspace_group } = req {
                let group = sub.groups.iter().find(|g| g.handle == workspace_group);
                sub.pending.assigned = group.map(|group| (data.0.1, group.id));
            } else {
                sub.pending.workspace = Some(data.0.1);
            }
        }
    }
);
impl Dispatch<Manager, Data<()>> for State {
    fn request(
        state: &mut State,
        client: &Client,
        obj: &Manager,
        req: manager::Request,
        _: &Data<()>,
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
                    .map(|sub| std::mem::take(&mut sub.pending))
                    .unwrap_or_default();

                if let Some(i) = pending.workspace
                    && !state.session.lock.locked()
                    && crate::handlers::desktop::panel::is_trusted_panel(state, client)
                {
                    state
                        .trace
                        .push(crate::trace::Event::Action(Action::Workspace(i).name()));
                    state.focus_by_pointer();

                    if let Some((_, output)) = pending.assigned.filter(|(w, _)| *w == i)
                        && let Some(monitor) = state.outputs.iter().position(|o| o.id == output)
                    {
                        state.model.focus_monitor(monitor);
                    }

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

    fn destroyed(
        state: &mut State,
        _: wayland_server::backend::ClientId,
        obj: &Manager,
        _: &Data<()>,
    ) {
        state.panel.groups.retain(|sub| sub.manager != *obj);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
