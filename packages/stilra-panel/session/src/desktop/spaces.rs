//! Workspaces as the ext-workspace protocol reports them.

use super::*;

/// A workspace handle with its parsed index and state flags.
#[derive(Default)]
pub(super) struct SpaceSlot {
    pub(super) handle: Option<Space>,
    pub(super) index: Option<usize>,
    pub(super) flags: u32,
    /// The group of the output it is on.
    pub(super) group: Option<ObjectId>,
}

/// The workspaces of one output.
pub(super) struct OutputGroup {
    pub(super) handle: Group,
    pub(super) output: Option<OutputId>,
}

impl Workspaces for Desktop {
    fn workspace(&self, index: usize) -> Workspace {
        match self.committed[index].unwrap_or(Workspace::Empty) {
            Workspace::Occupied if !self.urgent[index].is_empty() => Workspace::Urgent,
            state => state,
        }
    }
}

impl Desktop {
    /// State of workspace `index` as the panel of `output` shows it. One that another
    /// output shows is not the active one here.
    pub fn workspace_on(&self, output: Option<OutputId>, index: usize) -> Workspace {
        match self.workspace(index) {
            Workspace::Active
                if output.is_some()
                    && self.homes[index].is_some()
                    && self.homes[index] != output =>
            {
                if self.urgent[index].is_empty() {
                    Workspace::Occupied
                } else {
                    Workspace::Urgent
                }
            }
            state => state,
        }
    }

    /// Workspace numbers (1..=10) the switcher shows: every occupied or active one, plus
    /// the lowest empty one as the slot to go to a new workspace.
    pub fn visible_workspaces(&self) -> Vec<usize> {
        let mut numbers = Vec::new();
        let mut empty_shown = false;

        for index in 0..self.committed.len() {
            if self.workspace(index) == Workspace::Empty {
                if empty_shown {
                    continue;
                }

                empty_shown = true;
            }

            numbers.push(index + 1);
        }

        numbers
    }
}

impl Desktop {
    pub fn handle_group_event(&mut self, handle: &Group, event: group::Event) {
        let id = handle.id();

        match event {
            group::Event::OutputEnter { output } => {
                let group = self.groups.entry(id).or_insert_with(|| OutputGroup {
                    handle: handle.clone(),
                    output: None,
                });
                group.output = output.data::<OutputId>().copied();
            }
            group::Event::OutputLeave { .. } => {
                if let Some(group) = self.groups.get_mut(&id) {
                    group.output = None;
                }
            }
            group::Event::WorkspaceEnter { workspace } => {
                self.spaces.entry(workspace.id()).or_default().group = Some(id);
            }
            group::Event::WorkspaceLeave { workspace } => {
                if let Some(slot) = self.spaces.get_mut(&workspace.id())
                    && slot.group == Some(id)
                {
                    slot.group = None;
                }
            }
            group::Event::Removed => {
                self.groups.remove(&id);
                handle.destroy();
            }
            _ => {}
        }
    }

    pub fn handle_manager_event(&mut self, event: manager::Event) {
        if matches!(event, manager::Event::Done | manager::Event::Finished) {
            self.committed.fill(None);
            self.homes.fill(None);

            if matches!(event, manager::Event::Done) {
                for slot in self.spaces.values() {
                    let (Some(index), flags) = (slot.index, slot.flags) else {
                        continue;
                    };

                    self.homes[index] = slot
                        .group
                        .as_ref()
                        .and_then(|group| self.groups.get(group)?.output);
                    self.committed[index] = Some(if flags & space::State::Active.bits() != 0 {
                        Workspace::Active
                    } else if flags & space::State::Hidden.bits() != 0 {
                        Workspace::Empty
                    } else {
                        Workspace::Occupied
                    });
                }
            }

            self.changed = true;
        }
    }

    pub fn handle_space_event(&mut self, handle: &Space, event: space::Event) {
        let spaces = &mut self.spaces;
        spaces.entry(handle.id()).or_default().handle = Some(handle.clone());

        match event {
            space::Event::Name { name } => {
                spaces.entry(handle.id()).or_default().index = name
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=10).contains(n))
                    .map(|n| n - 1)
            }
            space::Event::State { state } => {
                spaces.entry(handle.id()).or_default().flags = state.into()
            }
            space::Event::Removed => {
                spaces.remove(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
    }
}
