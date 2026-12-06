use super::{Desktop, Workspace};
use crate::layout::Rect;

/// One version of the complete layout on an output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TileZones {
    monitor: usize,
    workspace: usize,
    revision: u64,
}

/// Column chosen in the tiled layout shown on an output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TileDrop {
    pub zones: TileZones,
    column: usize,
    pub rect: Rect,
}

impl Workspace {
    pub(super) fn reset_zones(&mut self) {
        self.reserved = false;

        for window in &mut self.windows {
            window.column = None;
        }
    }
}

impl Desktop {
    /// Picks the closest configured column, including columns without windows.
    pub fn tile_drop_at(&self, monitor: usize, x: i32) -> Option<TileDrop> {
        let workspace = self.workspace_on(monitor)?;
        let space = &self.spaces[workspace];
        let (column, rect) = space.zones.closest(x)?;

        Some(TileDrop {
            zones: TileZones {
                monitor,
                workspace,
                revision: space.tile_revision,
            },
            column,
            rect,
        })
    }

    fn zones_current(&self, zones: TileZones) -> bool {
        self.workspace_on(zones.monitor) == Some(zones.workspace)
            && self.spaces[zones.workspace].tile_revision == zones.revision
    }

    /// Enumerates the rectangles from the same layout revision as the target.
    pub fn tile_zones(&self, zones: TileZones) -> impl Iterator<Item = Rect> + '_ {
        self.zones_current(zones)
            .then(|| self.spaces[zones.workspace].zones.rects())
            .into_iter()
            .flatten()
    }

    /// Appends a floating window to the chosen column and keeps every column reserved.
    pub fn tile_drop(&mut self, id: u32, target: TileDrop) -> bool {
        if !self.zones_current(target.zones) {
            return false;
        }

        let Some(source) = self.workspace_of(id).filter(|_| self.floating(id)) else {
            return false;
        };

        let mut window = self.spaces[source].remove(id).unwrap();
        window.floating = false;
        window.saved = Some(window.rect);
        window.column = Some(target.column);
        let workspace = target.zones.workspace;
        let space = &mut self.spaces[workspace];
        space.reserved = true;
        space.index = space.tiled();
        space.windows.insert(space.index, window);
        self.focused = target.zones.monitor;

        if source != workspace {
            self.retile(source);
        }

        self.retile(workspace);

        true
    }
}
