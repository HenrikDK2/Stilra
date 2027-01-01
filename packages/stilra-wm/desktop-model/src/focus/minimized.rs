use super::Desktop;

impl Desktop {
    /// Next window on this workspace in opening order, including hidden windows.
    pub fn next_window_id(&self) -> Option<u32> {
        let current = self.current();
        let space = &self.spaces[self.active()];

        space
            .windows
            .iter()
            .chain(space.minimized.iter().map(|(_, window)| window))
            .map(|window| window.id)
            .filter(|&id| Some(id) != current)
            .min_by_key(|&id| (Some(id) <= current, id))
    }

    /// Whether a managed window has been removed from its workspace layout.
    pub fn minimized(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .any(|space| space.minimized.iter().any(|(_, window)| window.id == id))
    }

    /// Hide a window or put it back in its saved tile, without taking focus.
    pub fn set_minimized(&mut self, id: u32, minimized: bool) -> bool {
        let Some(workspace) = self.workspace_of(id) else {
            return false;
        };

        let space = &mut self.spaces[workspace];

        if minimized {
            let Some(mut slot) = space.windows.iter().position(|window| window.id == id) else {
                return false;
            };

            let Some(window) = space.remove(id) else {
                return false;
            };

            if !window.floating {
                for (other_slot, _) in space.minimized.iter().filter(|(_, other)| !other.floating) {
                    if *other_slot > slot {
                        break;
                    }

                    slot += 1;
                }
            }

            let index = space
                .minimized
                .partition_point(|(other_slot, _)| *other_slot < slot);
            space.minimized.insert(index, (slot, window));
        } else {
            let Some(index) = space
                .minimized
                .iter()
                .position(|(_, window)| window.id == id)
            else {
                return false;
            };

            let (slot, window) = space.minimized.remove(index);

            let slot = if window.floating {
                space.windows.len()
            } else {
                let earlier_hidden = space.minimized[..index]
                    .iter()
                    .filter(|(_, other)| !other.floating)
                    .count();
                slot.saturating_sub(earlier_hidden).min(space.tiled())
            };

            if !space.windows.is_empty() && slot <= space.index {
                space.index += 1;
            }

            space.windows.insert(slot, window);
        }

        self.retile(workspace);

        true
    }
}
