//! A client's view of the workspaces: its protocol objects and what it asked for.

use wayland_protocols::ext::workspace::v1::server::{
    ext_workspace_group_handle_v1 as group, ext_workspace_handle_v1 as space,
    ext_workspace_manager_v1 as manager,
};
use wayland_server::protocol::wl_output;

pub type Manager = manager::ExtWorkspaceManagerV1;
pub type Group = group::ExtWorkspaceGroupHandleV1;
pub type Space = space::ExtWorkspaceHandleV1;

pub struct Subscription {
    pub manager: Manager,
    pub groups: Vec<OutputGroup>,
    pub handles: Vec<Workspace>,
    pub pending: Activation,
}

/// What the next commit does.
#[derive(Clone, Copy, Default)]
pub struct Activation {
    pub workspace: Option<usize>,
    /// Workspace and the id of the output it should open on.
    pub assigned: Option<(usize, u32)>,
}

pub struct OutputGroup {
    pub id: u32,
    pub handle: Group,
    pub outputs: Vec<wl_output::WlOutput>,
}

pub struct Workspace {
    pub handle: Space,
    pub flags: space::State,
    pub output: u32,
}
