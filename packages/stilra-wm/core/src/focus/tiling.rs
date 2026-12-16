//! Workspace layout selection, tile geometry and initial window placement.

use super::{Desktop, OutputAspect, Window, Workspace};
use crate::layout::{Layout, Rect};

pub(super) fn has_aspect_default(layouts: &[Layout]) -> bool {
    layouts
        .get(1)
        .is_some_and(|layout| layout.alternate.is_some())
}

impl Workspace {
    /// Sets every tiled window's rectangle and the drop zones from the layout.
    pub(super) fn arrange_tiles(&mut self, layout: &Layout) {
        let area = self.area;
        let count = self.tiled();
        let kept = self.kept_slots();

        if let Some(kept) = kept {
            self.arrange_reserved(kept, layout);
            return;
        }

        let tiles = &mut self.windows[..count];
        let column =
            |slot, window: &Window| window.column.unwrap_or_else(|| layout.slot_column(slot));
        self.zones.rebuild(
            layout,
            area,
            self.gap_scale,
            tiles
                .iter()
                .enumerate()
                .map(|(slot, window)| column(slot, window)),
        );

        if self.reserved {
            for (slot, window) in tiles.iter_mut().enumerate() {
                window.rect = self.zones.next_row(column(slot, window));
            }

            return;
        }

        // Numbered windows keep slot order once their workspace falls back to the layout.
        let order = self.reservations.is_some().then(|| {
            let mut order: Vec<usize> = (0..count).collect();
            // perf-ok: stable order matters (equal reservations keep window index order)
            order.sort_by_key(|&i| self.windows[i].reservation.unwrap_or(u8::MAX));
            order
        });

        layout.arrange(area.w, area.h, count, self.gap_scale, |i, mut rect| {
            rect.x += area.x;
            rect.y += area.y;
            self.windows[order.as_ref().map_or(i, |order| order[i])].rect = rect;
        });
    }

    pub(super) fn use_default_layout(&mut self, layouts: &[Layout]) {
        self.layout = usize::from(self.aspect == OutputAspect::Wide && has_aspect_default(layouts));
    }

    pub(super) fn opening_rect(&self, layout: &Layout, slot: usize) -> Rect {
        let area = self.area;
        let mut rect = Rect::default();
        layout.arrange(
            area.w,
            area.h,
            self.tiled() + 1,
            self.gap_scale,
            |i, tile| {
                if i == slot {
                    rect = tile;
                }
            },
        );
        rect.x += area.x;
        rect.y += area.y;

        rect
    }
}

impl Desktop {
    pub fn replace_layouts(&mut self, layouts: Vec<Layout>) {
        if self.layouts == layouts {
            return;
        }

        let was_automatic = has_aspect_default(&self.layouts);
        let automatic = has_aspect_default(&layouts);

        for space in &mut self.spaces {
            let previous = &self.layouts[space.layout];
            let keep = space.layout_selected || (!was_automatic && !automatic);
            let matching = keep
                .then(|| {
                    // perf-ok: small bounded `layouts`; linear scan beats building an index
                    layouts
                        .iter()
                        .position(|layout| layout.name == previous.name)
                })
                .flatten();

            if let Some(index) = matching {
                space.layout = index;
            } else {
                space.layout_selected = false;
                space.use_default_layout(&layouts);
            }

            let current = &layouts[space.layout];

            if current.name != previous.name
                || current.column_count() != previous.column_count()
                || current.alternate != previous.alternate
            {
                space.reset_zones();
            }
        }

        self.layouts = layouts;

        for i in 0..self.spaces.len() {
            self.retile(i)
        }
    }

    pub(super) fn retile(&mut self, workspace: usize) {
        // Shown workspaces take their monitor's gap scale; hidden ones keep theirs.
        if let Some(monitor) = self.monitor_of_workspace(workspace) {
            self.spaces[workspace].gap_scale = self.monitors[monitor].gap_scale;
        }

        let space = &mut self.spaces[workspace];
        space.tile_revision = space.tile_revision.wrapping_add(1);
        space.arrange_tiles(&self.layouts[space.layout]);
    }

    /// Rectangle a new tiled window would get on the active workspace.
    pub fn next_window(&self) -> Rect {
        let space = &self.spaces[self.active()];
        let layout = &self.layouts[space.layout];

        space.opening_rect(layout, layout.opening_slot(space.tiled()))
    }

    pub fn cycle_layout(&mut self, forward: bool) {
        let n = self.layouts.len();

        if n == 1 {
            return;
        }

        let space = &mut self.spaces[self.active()];
        space.layout = (space.layout + if forward { 1 } else { n - 1 }) % n;
        space.layout_selected = true;
        space.reset_zones();
        self.retile(self.active());
    }
}
