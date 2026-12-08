//! Per-workspace window order, focus, floating stack and fullscreen state.

mod area;
mod minimized;
mod monitors;
mod navigation;
mod reservations;
mod stack;
mod tile_drop;
mod tiling;
pub use tile_drop::TileDrop;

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
    /// The current tiled placement came from a drag drop.
    placed_by_drop: bool,
    /// Column chosen by a manual drop on this workspace's layout.
    column: Option<usize>,
    reservation: Option<u8>,
    /// Current outer rectangle in output coordinates.
    rect: Rect,
}

#[derive(Default, PartialEq, Eq)]
enum FocusSelection {
    #[default]
    Remembered,
    Unfocused,
}

/// One workspace's windows and focus.
///
/// Tiled windows precede the floating stack. `index` remembers a window
/// even while focus is suppressed. It is zero when the workspace is empty.
#[derive(Default)]
struct Workspace {
    windows: Vec<Window>,
    /// Hidden windows retain their placement and tiled position.
    minimized: Vec<(usize, Window)>,
    /// Focused position in `windows`.
    index: usize,
    /// An empty active workspace can receive a silent map without taking focus.
    focus_selection: FocusSelection,
    /// Position in `Desktop::layouts`.
    layout: usize,
    /// A layout chosen with the cycle action overrides the output default.
    layout_selected: bool,
    /// Aspect class of the output the workspace was last fitted to.
    aspect: OutputAspect,
    /// New and arriving windows float instead of tiling.
    floating_mode: bool,
    /// Usable area the workspace was last tiled for: its monitor's while
    /// shown, kept while hidden. Window rectangles are canvas coordinates.
    area: Rect,
    tile_revision: u64,
    /// A manual drop reserves the full layout until the layout changes.
    reserved: bool,
    reservations: Option<Box<reservations::Reservations>>,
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

        if self.windows.is_empty() {
            self.focus_selection = FocusSelection::Remembered;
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
    aspect: OutputAspect,
    /// Output scale in 120ths; configured gaps are logical and grow with it.
    gap_scale: u32,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum OutputAspect {
    #[default]
    Standard,
    Wide,
}

impl Desktop {
    pub fn new(layouts: Vec<Layout>, w: i32, h: i32) -> Self {
        assert!(!layouts.is_empty());
        let area = Rect::new(0, 0, w, h);
        let mut spaces: [Workspace; WORKSPACES] = Default::default();
        let aspect = OutputAspect::for_size((w, h));

        for space in &mut spaces {
            space.aspect = aspect;
            space.use_default_layout(&layouts);
            space.area = area;
            space.gap_scale = 120;
        }

        let mut desktop = Self {
            spaces,
            monitors: vec![Monitor {
                area,
                workspace: 0,
                aspect,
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

    /// Persistent window stacking and geometry, including hidden workspaces.
    pub fn workspace_scene(
        &self,
        workspace: usize,
    ) -> impl Iterator<Item = (u32, Rect, bool)> + '_ {
        let space = &self.spaces[workspace];
        let fullscreen = space
            .windows
            .get(space.index)
            .filter(|window| window.fullscreen);

        space.windows.iter().filter_map(move |window| {
            if fullscreen.is_some_and(|full| full.id != window.id) {
                return None;
            }

            Some((window.id, window.rect, window.floating))
        })
    }

    pub fn reserve(&mut self, total: usize) {
        for space in &mut self.spaces {
            space
                .windows
                .reserve(total.saturating_sub(space.windows.len()));
            space
                .minimized
                .reserve(total.saturating_sub(space.minimized.len()));
        }
    }

    /// Adds a window to the rule's workspace, else the active one.
    ///
    /// With `geometry` the window floats. A tiled window takes its free
    /// reserved slot or the layout's ordinary opening position. A silent
    /// rule keeps the active workspace and focus and places floating windows
    /// below the floating stack.
    pub fn insert_with_geometry(&mut self, id: u32, rule: Option<&App>, geometry: Option<Rect>) {
        let target = rule.and_then(|app| app.workspace).unwrap_or(self.active());
        let silent = rule.is_some_and(|app| app.silent);

        if !silent {
            self.switch(target);
        }

        let active = self.active();
        let space = &mut self.spaces[target];
        let area = space.area;
        let opening_slot = self.layouts[space.layout].opening_slot(space.tiled());
        let reservation = geometry
            .is_none()
            .then(|| space.available_slot(rule))
            .flatten();
        if silent && target == active && space.windows.is_empty() {
            space.focus_selection = FocusSelection::Unfocused;
        }

        let slot = match (geometry.is_some(), silent) {
            (false, _) => opening_slot,
            (true, true) => space.tiled(),
            (true, false) => space.windows.len(),
        };

        let index = if silent && !space.windows.is_empty() {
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
                slot: opening_slot,
                saved: None,
                placed_by_drop: false,
                column: None,
                reservation,
                rect: geometry.map(|rect| bounded(rect, area)).unwrap_or_default(),
            },
        );
        space.index = index;
        space.mark_used(reservation);

        self.retile(target)
    }

    pub fn remove(&mut self, id: u32) {
        for (i, space) in self.spaces.iter_mut().enumerate() {
            if space.remove(id).is_some() {
                self.retile(i);
                break;
            }

            if let Some(index) = space
                .minimized
                .iter()
                .position(|(_, window)| window.id == id)
            {
                space.minimized.remove(index);
                break;
            }
        }
    }

    pub fn workspace_of(&self, id: u32) -> Option<usize> {
        self.spaces.iter().position(|space| {
            space.windows.iter().any(|w| w.id == id)
                || space.minimized.iter().any(|(_, window)| window.id == id)
        })
    }

    pub fn tiled(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .any(|space| space.windows[..space.tiled()].iter().any(|w| w.id == id))
    }

    /// Focused window on the active workspace.
    pub fn current(&self) -> Option<u32> {
        self.current_on(self.focused)
    }

    pub fn fullscreen(&self, id: u32) -> bool {
        self.spaces
            .iter()
            .flat_map(|space| {
                space
                    .windows
                    .iter()
                    .chain(space.minimized.iter().map(|(_, window)| window))
            })
            .any(|w| w.id == id && w.fullscreen)
    }

    pub fn set_fullscreen(&mut self, id: u32, on: bool) {
        if let Some(window) = self
            .spaces
            .iter_mut()
            .flat_map(|space| {
                space
                    .windows
                    .iter_mut()
                    .chain(space.minimized.iter_mut().map(|(_, window)| window))
            })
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
