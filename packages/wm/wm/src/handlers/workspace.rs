use super::*;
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
    group: Group,
    handles: Vec<(Space, space::State)>,
    pending: Option<usize>,
}

fn flags(state: &State, index: usize) -> space::State {
    if state.model.active_workspace() == index {
        space::State::Active
    } else if state.model.workspace_windows(index).len() == 0 {
        space::State::Hidden
    } else {
        space::State::empty()
    }
}

impl Subscription {
    pub(super) fn output_enter(&self, out: &wl_output::WlOutput) {
        if self.group.is_alive() && self.group.id().same_client_as(&out.id()) {
            self.group.output_enter(out);
            self.manager.done();
        }
    }
}

pub(super) fn update(state: &mut State) {
    if state.panel.groups.is_empty() {
        return;
    }

    let states: [_; 10] = std::array::from_fn(|i| flags(state, i));

    for sub in &mut state.panel.groups {
        let mut changed = false;

        for ((handle, previous), current) in sub.handles.iter_mut().zip(states) {
            if handle.is_alive() && *previous != current {
                handle.state(current);
                *previous = current;
                changed = true;
            }
        }

        if changed {
            sub.manager.done();
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, Manager, _>(1, ());
}

impl GlobalDispatch<Manager, ()> for State {
    fn can_view(client: Client, _: &()) -> bool {
        super::security_context::unrestricted(&client)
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
        let Ok(group) = client.create_resource::<Group, _, State>(dh, 1, ()) else {
            return;
        };

        manager.workspace_group(&group);
        group.capabilities(group::GroupCapabilities::empty());

        for out in &state.wl_outputs {
            if out.is_alive() && manager.id().same_client_as(&out.id()) {
                group.output_enter(out);
            }
        }

        let mut handles = Vec::with_capacity(10);

        for i in 0..10 {
            let Ok(handle) = client.create_resource::<Space, _, State>(dh, 1, (manager.clone(), i))
            else {
                return;
            };
            manager.workspace(&handle);
            handle.name((i + 1).to_string());
            handle.coordinates((i as u32).to_ne_bytes().to_vec());
            handle.capabilities(space::WorkspaceCapabilities::Activate);
            let flags = flags(state, i);
            handle.state(flags);
            group.workspace_enter(&handle);
            handles.push((handle, flags));
        }

        manager.done();
        state.panel.groups.push(Subscription {
            manager,
            group,
            handles,
            pending: None,
        });
    }
}

requests!(group::ExtWorkspaceGroupHandleV1);
requests!(
    space::ExtWorkspaceHandleV1,
    (Manager, usize),
    |state, _obj, req, data, _init| {
        if matches!(req, space::Request::Activate)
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
        _: &Client,
        obj: &Manager,
        req: manager::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match req {
            manager::Request::Commit => {
                if let Some(i) = state
                    .panel
                    .groups
                    .iter_mut()
                    .find(|sub| sub.manager == *obj)
                    .and_then(|sub| sub.pending.take())
                {
                    state
                        .trace
                        .push(crate::trace::Event::Action(Action::Workspace(i).name()));
                    state.execute(Action::Workspace(i));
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
