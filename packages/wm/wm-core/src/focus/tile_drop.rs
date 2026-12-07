use super::{Desktop, FocusSelection, Workspace, tiling::has_aspect_default};
use crate::layout::Rect;

/// A drop's insertion slot and final geometry for one layout revision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TileDrop {
    monitor: usize,
    workspace: usize,
    revision: u64,
    column: usize,
    opening_slot: Option<usize>,
    pub rect: Rect,
}

impl Workspace {
    pub(super) fn reset_zones(&mut self) {
        self.reserved = false;

        for window in self
            .windows
            .iter_mut()
            .chain(self.minimized.iter_mut().map(|(_, window)| window))
        {
            window.column = None;
        }
    }
}

impl Desktop {
    /// Picks the closest configured column, including columns without windows.
    pub fn tile_drop_at(
        &self,
        monitor: usize,
        x: i32,
        previous: Option<TileDrop>,
    ) -> Option<TileDrop> {
        let workspace = self.workspace_on(monitor)?;
        let space = &self.spaces[workspace];
        let layout = &self.layouts[space.layout];
        let empty_master_stack = space.layout == 0
            && has_aspect_default(&self.layouts)
            && !space.reserved
            && space.reservations.is_none()
            && space.windows.first().is_none_or(|window| window.floating);

        let column = if empty_master_stack {
            // The first master occupies the whole usable area, including its center.
            layout.slot_column(layout.opening_slot(0))
        } else {
            space.zones.closest(x)?
        };

        if let Some(target) = previous
            && target.monitor == monitor
            && target.column == column
            && self.drop_current(target)
        {
            return Some(target);
        }

        let slot = layout.opening_slot(space.tiled());
        let opening_slot =
            (!space.reserved && space.reservations.is_none() && layout.slot_column(slot) == column)
                .then_some(slot);
        let rect = opening_slot.map_or_else(
            || {
                space
                    .zones
                    .append_rect(layout, space.area, space.gap_scale, column)
            },
            |slot| space.opening_rect(layout, slot),
        );

        Some(TileDrop {
            monitor,
            workspace,
            revision: space.tile_revision,
            column,
            opening_slot,
            rect,
        })
    }

    fn drop_current(&self, target: TileDrop) -> bool {
        self.workspace_on(target.monitor) == Some(target.workspace)
            && self.spaces[target.workspace].tile_revision == target.revision
    }

    /// Tiles a floating window in the slot predicted for the chosen column.
    pub fn tile_drop(&mut self, id: u32, target: TileDrop) -> bool {
        if !self.drop_current(target) {
            return false;
        }

        let Some(source) = self.workspace_of(id).filter(|_| self.floating(id)) else {
            return false;
        };

        let mut window = self.spaces[source].remove(id).unwrap();
        window.floating = false;
        window.placed_by_drop = true;
        window.saved = Some(window.rect);
        window.reservation = None;
        window.column = target.opening_slot.is_none().then_some(target.column);
        let workspace = target.workspace;
        let space = &mut self.spaces[workspace];
        space.reserved |= window.column.is_some();
        space.index = target.opening_slot.unwrap_or_else(|| space.tiled());
        space.focus_selection = FocusSelection::Remembered;
        space.windows.insert(space.index, window);
        self.focused = target.monitor;

        if source != workspace {
            self.retile(source);
        }

        self.retile(workspace);

        true
    }
}
