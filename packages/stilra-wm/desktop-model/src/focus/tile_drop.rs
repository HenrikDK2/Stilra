use super::{Desktop, FocusSelection, Window, Workspace, tiling::has_aspect_default};
use crate::layout::{Layout, Rect};

/// A drop's insertion slot and final geometry for one layout revision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TileDrop {
    monitor: usize,
    workspace: usize,
    revision: u64,
    column: usize,
    opening_slot: Option<usize>,
    /// Vacant numbered slot in the chosen column that the drop claims.
    claim: Option<u8>,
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

    /// Geometry a dropped window gets after claiming `slot`, from a scratch arrangement.
    fn claimed_rect(&self, layout: &Layout, slot: u8) -> Rect {
        let tiled = self.tiled();
        let mut windows = self.windows[..tiled].to_vec();
        windows.push(Window {
            id: 0,
            fullscreen: false,
            floating: false,
            slot: tiled,
            saved: None,
            placed_by_drop: true,
            column: None,
            reservation: Some(slot),
            rect: Rect::default(),
        });
        let mut scratch = Workspace {
            windows,
            minimized: self.minimized.clone(),
            area: self.area,
            reserved: self.reserved,
            reservations: self.reservations.clone(),
            gap_scale: self.gap_scale,
            ..Workspace::default()
        };

        scratch.mark_used(Some(slot));
        scratch.arrange_tiles(layout);

        scratch.windows[tiled].rect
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
        let plain = space.reservations.is_none();
        let empty_master_stack = space.layout == 0
            && has_aspect_default(&self.layouts)
            && !space.reserved
            && plain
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

        let claim = space.vacant_slot_in(layout, column);
        let slot = layout.opening_slot(space.tiled());
        let opening_slot =
            (claim.is_none() && !space.reserved && plain && layout.slot_column(slot) == column)
                .then_some(slot);
        let rect = match (claim, opening_slot) {
            (Some(claim), _) => space.claimed_rect(layout, claim),
            (None, Some(slot)) => space.opening_rect(layout, slot),
            (None, None) => space
                .zones
                .append_rect(layout, space.area, space.gap_scale, column),
        };

        Some(TileDrop {
            monitor,
            workspace,
            revision: space.tile_revision,
            column,
            opening_slot,
            claim,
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

        let Some(mut window) = self.spaces[source].remove(id) else {
            return false;
        };
        window.floating = false;
        window.placed_by_drop = true;
        window.saved = Some(window.rect);
        window.reservation = target.claim;
        window.column =
            (target.claim.is_none() && target.opening_slot.is_none()).then_some(target.column);
        let workspace = target.workspace;
        let space = &mut self.spaces[workspace];
        space.reserved |= window.column.is_some();
        space.mark_used(target.claim);
        space.index = target.opening_slot.unwrap_or_else(|| space.tiled());
        space.focus_selection = FocusSelection::Remembered;
        space.windows.insert(space.index, window);
        self.by_window.insert(id, workspace);
        self.focused = target.monitor;

        if source != workspace {
            self.retile(source);
        }

        self.retile(workspace);

        true
    }
}
