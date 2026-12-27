//! A set of workspaces, such as the ones a monitor owns.

/// Workspaces are zero-based, up to this limit.
pub const WORKSPACES: usize = 10;

/// Bottom-to-top order of the floating windows on the visible workspaces.
pub trait FloatingStack {
    fn stack(&self) -> impl Iterator<Item = u32> + '_;
}

/// Workspace indices, at most one of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceSet(u16);

const _: () = assert!(WORKSPACES <= u16::BITS as usize);

impl WorkspaceSet {
    /// Adds a workspace; `false` when the set already has it.
    pub fn insert(&mut self, workspace: usize) -> bool {
        debug_assert!(workspace < WORKSPACES);
        let added = !self.contains(workspace);
        self.0 |= 1 << workspace;

        added
    }

    pub fn contains(self, workspace: usize) -> bool {
        workspace < WORKSPACES && self.0 & (1 << workspace) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The workspaces, lowest first.
    pub fn iter(self) -> impl Iterator<Item = usize> {
        (0..WORKSPACES).filter(move |&workspace| self.contains(workspace))
    }
}
