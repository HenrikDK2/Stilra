//! Workspaces as the ext-workspace protocol reports them.

use super::*;

/// A workspace handle with its parsed index and state flags.
#[derive(Default)]
pub(super) struct SpaceSlot {
    pub(super) handle: Option<Space>,
    pub(super) index: Option<usize>,
    pub(super) flags: u32,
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

delegate_noop!(State: ignore Group);

impl Dispatch<Manager, ()> for State {
    wayland_client::event_created_child!(State, Manager, [0 => (Group, ()), 1 => (Space, ())]);

    fn event(
        state: &mut Self,
        _: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, manager::Event::Done | manager::Event::Finished) {
            let desktop = &mut state.desktop;
            desktop.committed.fill(None);

            if matches!(event, manager::Event::Done) {
                for slot in desktop.spaces.values() {
                    let (Some(index), flags) = (slot.index, slot.flags) else {
                        continue;
                    };

                    desktop.committed[index] = Some(if flags & space::State::Active.bits() != 0 {
                        Workspace::Active
                    } else if flags & space::State::Hidden.bits() != 0 {
                        Workspace::Empty
                    } else {
                        Workspace::Occupied
                    });
                }
            }

            desktop.changed = true;
        }
    }
}

impl Dispatch<Space, ()> for State {
    fn event(
        state: &mut Self,
        handle: &Space,
        event: space::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let spaces = &mut state.desktop.spaces;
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
