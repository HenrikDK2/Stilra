use super::Desktop;
use crate::layout::Rect;

/// Insertion point in the tiled layout shown on an output.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TileDrop {
    monitor: usize,
    workspace: usize,
    hover: Option<(usize, bool)>,
    revision: u64,
}

impl TileDrop {
    fn slot(self) -> usize {
        self.hover
            .map_or(0, |(slot, after)| slot + usize::from(after))
    }
}

impl Desktop {
    /// Picks the nearest tile across gaps and inserts before or after its midpoint.
    pub fn tile_drop_at(&self, monitor: usize, x: i32, y: i32) -> Option<TileDrop> {
        let workspace = self.workspace_on(monitor)?;
        let space = &self.spaces[workspace];
        let tiles = &space.windows[..space.tiled()];
        let hover = tiles
            .iter()
            .enumerate()
            .min_by_key(|(_, window)| {
                let rect = window.rect;
                let dx = (rect.x - x).max(x - (rect.x + rect.w - 1)).max(0);
                let dy = (rect.y - y).max(y - (rect.y + rect.h - 1)).max(0);
                i64::from(dx).pow(2) + i64::from(dy).pow(2)
            })
            .map(|(slot, window)| {
                let rect = window.rect;
                let layout = &self.layouts[space.layout];
                let first = layout.slot_column(slot);
                let second = layout.slot_column(slot + 1);

                let after = if first == second {
                    y >= rect.y + rect.h / 2
                } else {
                    let right_half = x >= rect.x + rect.w / 2;
                    right_half == (second > first)
                };
                (slot, after)
            });

        Some(TileDrop {
            monitor,
            workspace,
            hover,
            revision: space.tile_revision,
        })
    }

    /// Uses the same layout as retile, with one extra occupied slot.
    pub fn tile_drop_rect(&self, target: TileDrop) -> Rect {
        if target.hover.is_none() {
            let space = &self.spaces[target.workspace];
            return self.layouts[space.layout].full_tile(space.area, space.gap_scale);
        }

        self.new_tile_rect(target.workspace, target.slot())
    }

    /// Moves a floating window directly to the chosen slot and focuses it.
    pub fn tile_drop(&mut self, id: u32, target: TileDrop) -> bool {
        let Some(source) = self.workspace_of(id).filter(|_| self.floating(id)) else {
            return false;
        };

        let mut window = self.spaces[source].remove(id).unwrap();
        window.floating = false;
        window.saved = Some(window.rect);
        let space = &mut self.spaces[target.workspace];

        if target.hover.is_none() {
            space.full_tile = Some(id);
        }

        space.index = target.slot();
        space.windows.insert(space.index, window);
        self.focused = target.monitor;
        self.retile(target.workspace);

        true
    }
}
