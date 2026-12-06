//! Per-workspace window order, focus, floating stack and fullscreen state.

mod area;
mod monitors;
mod navigation;
mod stack;
mod tile_drop;
pub use tile_drop::{TileDrop, TileZones};

use crate::config::App;
use crate::floating::bounded;
use crate::layout::{Layout, Rect};

/// Number of workspaces; workspace indices run from 0 to `WORKSPACES - 1`.
pub const WORKSPACES: usize = 10;

/// One managed window's placement state.
#[derive(Clone, Copy)]
struct Window {
    id: u32,
    fullscreen: bool,
    floating: bool,
    /// Tiled position to return to when a floating window tiles again.
    slot: usize,
    /// Last floating rectangle, restored when the window floats again.
    saved: Option<Rect>,
    /// Column chosen by a manual drop on this workspace's layout.
    column: Option<usize>,
    /// Current outer rectangle in output coordinates.
    rect: Rect,
}

/// One workspace's windows and focus.
///
/// Invariants: `windows` holds tiled windows first, in slot order, then
/// floating windows bottom to top. `index` is the focused window and stays
/// below `windows.len()`, or is 0 when the workspace is empty.
#[derive(Default)]
struct Workspace {
    windows: Vec<Window>,
    /// Focused position in `windows`.
    index: usize,
    /// Position in `Desktop::layouts`.
    layout: usize,
    /// New and arriving windows float instead of tiling.
    floating_mode: bool,
    /// Usable area the workspace was last tiled for: its monitor's while
    /// shown, kept while hidden. Window rectangles are canvas coordinates.
    area: Rect,
    tile_revision: u64,
    /// A manual drop reserves the full layout until the layout changes.
    reserved: bool,
    zones: crate::layout::Zones,
    /// Gap scale (120ths) the workspace was last tiled with: its monitor's.
    gap_scale: u32,
}

impl Workspace {
    fn tiled(&self) -> usize {
        self.windows.partition_point(|w| !w.floating)
    }

    fn remove(&mut self, id: u32) -> Option<Window> {
        let i = self.windows.iter().position(|window| window.id == id)?;
        let removed = self.windows.remove(i);

        // Keep focus on the same window, or reset it when focus fell off the end.
        if i < self.index {
            self.index -= 1
        }

        if self.index >= self.windows.len() {
            self.index = 0
        }

        Some(removed)
    }
}

/// Window placement model for all workspaces.
///
/// Window ids are unique across workspaces. Tiled rectangles are recomputed
/// by `retile` after every change to a workspace's tiled windows, layout or
/// usable area.
pub struct Desktop {
    spaces: [Workspace; WORKSPACES],
    /// One per output, never empty; each shows a different workspace.
    monitors: Vec<Monitor>,
    /// Index in `monitors` that has keyboard focus.
    focused: usize,
    /// Never empty.
    layouts: Vec<Layout>,
    /// Gap scale (120ths) new monitors start with.
    gap_scale: u32,
}

/// One output's usable area and the workspace it shows.
#[derive(Clone, Copy)]
struct Monitor {
    area: Rect,
    workspace: usize,
    /// Output scale in 120ths; configured gaps are logical and grow with it.
    gap_scale: u32,
}

impl Desktop {
    pub fn new(layouts: Vec<Layout>, w: i32, h: i32) -> Self {
        assert!(!layouts.is_empty());
        let area = Rect::new(0, 0, w, h);
        let mut spaces: [Workspace; WORKSPACES] = Default::default();

        for space in &mut spaces {
            space.area = area;
            space.gap_scale = 120;
        }

        let mut desktop = Self {
            spaces,
            monitors: vec![Monitor {
                area,
                workspace: 0,
                gap_scale: 120,
            }],
            focused: 0,
            layouts,
            gap_scale: 120,
        };

        for workspace in 0..desktop.spaces.len() {
            desktop.retile(workspace);
        }

        desktop
    }

    /// Workspace shown on the focused monitor.
    fn active(&self) -> usize {
        self.monitors[self.focused].workspace
    }

    /// Sets the output scale (120ths) that multiplies configured gaps on
    /// every monitor, and retiles every workspace when it changed.
    pub fn set_gap_scale(&mut self, units_120: u32) {
        let unchanged =
            units_120 == self.gap_scale && self.monitors.iter().all(|m| m.gap_scale == units_120);

        if unchanged {
            return;
        }

        self.gap_scale = units_120;

        for monitor in &mut self.monitors {
            monitor.gap_scale = units_120;
        }

        for space in &mut self.spaces {
            space.gap_scale = units_120;
        }

        for i in 0..self.spaces.len() {
            self.retile(i)
        }
    }

    /// Sets one monitor's output scale (120ths) for gaps and retiles the
    /// workspace it shows when it changed.
    pub fn set_monitor_gap_scale(&mut self, monitor: usize, units_120: u32) {
        let Some(shown) = self.monitors.get_mut(monitor) else {
            return;
        };

        if shown.gap_scale == units_120 {
            return;
        }

        shown.gap_scale = units_120;
        let workspace = shown.workspace;
        self.retile(workspace);
    }

    pub fn active_workspace(&self) -> usize {
        self.active()
    }

    pub fn workspace_windows(
        &self,
        workspace: usize,
    ) -> impl ExactSizeIterator<Item = (u32, Rect)> + '_ {
        self.spaces[workspace]
            .windows
            .iter()
            .map(|w| (w.id, w.rect))
    }

    pub fn replace_layouts(&mut self, layouts: Vec<Layout>) {
        // Workspaces keep their layout by name, else fall back to the first.
        for space in &mut self.spaces {
            let previous = &self.layouts[space.layout];
            space.layout = layouts
                .iter()
                .position(|layout| layout.name == previous.name)
                .unwrap_or(0);

            if layouts[space.layout].name != previous.name
                || layouts[space.layout].column_count() != previous.column_count()
            {
                space.reset_zones();
            }
        }

        self.layouts = layouts;

        for i in 0..self.spaces.len() {
            self.retile(i)
        }
    }

    fn retile(&mut self, workspace: usize) {
        // Shown workspaces take their monitor's gap scale; hidden ones keep theirs.
        if let Some(monitor) = self.monitor_of_workspace(workspace) {
            self.spaces[workspace].gap_scale = self.monitors[monitor].gap_scale;
        }

        let space = &mut self.spaces[workspace];
        space.tile_revision = space.tile_revision.wrapping_add(1);
        let area = space.area;
        let layout = &self.layouts[space.layout];

        let count = space.tiled();
        let tiles = &mut space.windows[..count];
        let column =
            |slot, window: &Window| window.column.unwrap_or_else(|| layout.slot_column(slot));
        space.zones.rebuild(
            layout,
            area,
            space.gap_scale,
            tiles
                .iter()
                .enumerate()
                .map(|(slot, window)| column(slot, window)),
        );

        if space.reserved {
            for (slot, window) in tiles.iter_mut().enumerate() {
                window.rect = space.zones.next_row(column(slot, window));
            }

            return;
        }

        layout.arrange(area.w, area.h, count, space.gap_scale, |i, mut rect| {
            rect.x += area.x;
            rect.y += area.y;
            space.windows[i].rect = rect;
        });
    }

    /// Rectangle a new tiled window would get on the active workspace.
    pub fn next_window(&self) -> Rect {
        let space = &self.spaces[self.active()];
        let area = space.area;
        let layout = &self.layouts[space.layout];
        let mut rect = Rect::default();
        layout.arrange(
            area.w,
            area.h,
            space.tiled() + 1,
            space.gap_scale,
            |i, tile| {
                if i == 0 {
                    rect = tile
                }
            },
        );

        rect.x += area.x;
        rect.y += area.y;

        rect
    }

    pub fn cycle_layout(&mut self, forward: bool) {
        let n = self.layouts.len();

        if n == 1 {
            return;
        }

        let space = &mut self.spaces[self.active()];
        space.layout = (space.layout + if forward { 1 } else { n - 1 }) % n;
        space.reset_zones();
        self.retile(self.active());
    }

    pub fn reserve(&mut self, total: usize) {
        for space in &mut self.spaces {
            space
                .windows
                .reserve(total.saturating_sub(space.windows.len()))
        }
    }

    /// Adds a window to the rule's workspace, else the active one.
    ///
    /// With `geometry` the window floats there; otherwise it takes the first
    /// tiled slot. A silent rule keeps the active workspace and focus: its
    /// floating windows go below the floating stack instead of on top.
    pub fn insert_with_geometry(&mut self, id: u32, rule: Option<&App>, geometry: Option<Rect>) {
        let target = rule.and_then(|app| app.workspace).unwrap_or(self.active());
        let silent = rule.is_some_and(|app| app.silent);

        if !silent {
            self.switch(target);
        }

        let active = self.active();
        let space = &mut self.spaces[target];
        let area = space.area;

        let slot = match (geometry.is_some(), silent) {
            (false, _) => 0,
            (true, true) => space.tiled(),
            (true, false) => space.windows.len(),
        };

        let index = if silent && (target == active || !space.windows.is_empty()) {
            // Keep focus on the previously focused window.
            space.index + usize::from(slot <= space.index)
        } else {
            slot
        };

        space.windows.insert(
            slot,
            Window {
                id,
                fullscreen: false,
                floating: geometry.is_some(),
                slot: 0,
                saved: None,
                column: None,
                rect: geometry.map(|rect| bounded(rect, area)).unwrap_or_default(),
            },
        );
        space.index = index;

        self.retile(target)
    }

    pub fn remove(&mut self, id: u32) {
        for (i, space) in self.spaces.iter_mut().enumerate() {
            if space.remove(id).is_some() {
                self.retile(i);
                break;
            }
        }
    }

    pub fn workspace_of(&self, id: u32) -> Option<usize> {
        self.spaces
            .iter()
            .position(|space| space.windows.iter().any(|w| w.id == id))
    }

    pub fn tiled(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .any(|space| space.windows[..space.tiled()].iter().any(|w| w.id == id))
    }

    /// Focused window on the active workspace.
    pub fn current(&self) -> Option<u32> {
        let space = &self.spaces[self.active()];
        Some(space.windows.get(space.index)?.id)
    }

    pub fn fullscreen(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .flat_map(|space| &space.windows)
            .any(|w| w.id == id && w.fullscreen)
    }

    pub fn set_fullscreen(&mut self, id: u32, on: bool) {
        if let Some(window) = self
            .spaces
            .iter_mut()
            .flat_map(|space| &mut space.windows)
            .find(|w| w.id == id)
        {
            window.fullscreen = on;
        }
    }

    /// Toggles fullscreen on the focused window.
    pub fn toggle(&mut self) {
        let space = &mut self.spaces[self.active()];

        if let Some(window) = space.windows.get_mut(space.index) {
            window.fullscreen = !window.fullscreen
        }
    }
}
