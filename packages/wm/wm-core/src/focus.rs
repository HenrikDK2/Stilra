//! Per-workspace window order, focus, floating stack and fullscreen state.

mod area;
mod navigation;
mod stack;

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
    /// Visible workspace index.
    active: usize,
    /// Never empty.
    layouts: Vec<Layout>,
    /// Usable output area; window rectangles are in output coordinates.
    area: Rect,
    /// Output scale in 120ths; configured gaps are logical and grow with it.
    gap_scale: u32,
}

impl Desktop {
    pub fn new(layouts: Vec<Layout>, w: i32, h: i32) -> Self {
        assert!(!layouts.is_empty());
        Self {
            spaces: Default::default(),
            active: 0,
            layouts,
            area: Rect::new(0, 0, w, h),
            gap_scale: 120,
        }
    }

    /// Sets the output scale (120ths) that multiplies configured gaps, and
    /// retiles every workspace when it changed.
    pub fn set_gap_scale(&mut self, units_120: u32) {
        if units_120 == self.gap_scale {
            return;
        }

        self.gap_scale = units_120;

        for i in 0..self.spaces.len() {
            self.retile(i)
        }
    }

    pub fn active_workspace(&self) -> usize {
        self.active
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
            let name = &self.layouts[space.layout].name;
            space.layout = layouts
                .iter()
                .position(|layout| &layout.name == name)
                .unwrap_or(0);
        }

        self.layouts = layouts;

        for i in 0..self.spaces.len() {
            self.retile(i)
        }
    }

    fn retile(&mut self, workspace: usize) {
        let space = &mut self.spaces[workspace];
        let layout = &self.layouts[space.layout];
        layout.arrange(
            self.area.w,
            self.area.h,
            space.tiled(),
            self.gap_scale,
            |i, mut rect| {
                rect.x += self.area.x;
                rect.y += self.area.y;
                space.windows[i].rect = rect;
            },
        );
    }

    /// Rectangle a new tiled window would get on the active workspace.
    pub fn next_window(&self) -> Rect {
        let space = &self.spaces[self.active];
        let layout = &self.layouts[space.layout];
        let mut rect = Rect::default();
        layout.arrange(
            self.area.w,
            self.area.h,
            space.tiled() + 1,
            self.gap_scale,
            |i, tile| {
                if i == 0 {
                    rect = tile
                }
            },
        );

        rect.x += self.area.x;
        rect.y += self.area.y;

        rect
    }

    pub fn cycle_layout(&mut self, forward: bool) {
        let n = self.layouts.len();
        let space = &mut self.spaces[self.active];
        space.layout = (space.layout + if forward { 1 } else { n - 1 }) % n;
        self.retile(self.active);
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
        let target = rule.and_then(|app| app.workspace).unwrap_or(self.active);
        let silent = rule.is_some_and(|app| app.silent);

        if !silent {
            self.active = target;
        }

        let space = &mut self.spaces[target];

        let slot = match (geometry.is_some(), silent) {
            (false, _) => 0,
            (true, true) => space.tiled(),
            (true, false) => space.windows.len(),
        };

        let index = if silent && (target == self.active || !space.windows.is_empty()) {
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
                rect: geometry
                    .map(|rect| bounded(rect, self.area))
                    .unwrap_or_default(),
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
        let space = &self.spaces[self.active];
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
        let space = &mut self.spaces[self.active];

        if let Some(window) = space.windows.get_mut(space.index) {
            window.fullscreen = !window.fullscreen
        }
    }

    pub fn rect(&self, id: u32) -> Option<Rect> {
        self.spaces[self.active]
            .windows
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.rect)
    }

    /// Focuses a window on the active workspace; floating windows rise to
    /// the top of the stack.
    pub fn focus(&mut self, id: u32) {
        let space = &mut self.spaces[self.active];
        let Some(i) = space.windows.iter().position(|w| w.id == id) else {
            return;
        };

        if space.windows[i].floating {
            space.windows[i..].rotate_left(1);
            space.index = space.windows.len() - 1;
        } else {
            space.index = i;
        }
    }

    /// Activates a workspace; out-of-range indices are ignored.
    pub fn switch(&mut self, workspace: usize) {
        if workspace >= WORKSPACES {
            return;
        }

        self.active = workspace;
        let destination = &mut self.spaces[workspace];

        if destination.index >= destination.windows.len() {
            destination.index = 0;
        }
    }

    /// Moves the focused window to another workspace without following it.
    /// It lands on top of the floating stack if it floats there, else in the
    /// first tiled slot.
    pub fn send(&mut self, workspace: usize) {
        if workspace >= WORKSPACES || workspace == self.active {
            return;
        }

        let Some(id) = self.current() else {
            return;
        };

        let mut window = self.spaces[self.active]
            .remove(id)
            .expect("focused window is on the active workspace");
        let destination = &mut self.spaces[workspace];
        window.floating |= destination.floating_mode;
        destination.index = if window.floating {
            destination.windows.len()
        } else {
            0
        };
        destination.windows.insert(destination.index, window);

        self.retile(workspace);

        self.retile(self.active)
    }
}
