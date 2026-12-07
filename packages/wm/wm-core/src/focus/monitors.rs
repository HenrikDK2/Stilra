//! Monitors: each output shows one workspace (sway-like). Focus, workspace
//! switches and window moves across outputs, and output add/remove.

use super::area::relocate;
use super::{Desktop, FocusSelection, Monitor, OutputAspect, WORKSPACES};
use crate::action::Direction;
use crate::layout::Rect;

impl OutputAspect {
    pub(super) fn for_size((width, height): (i32, i32)) -> Self {
        if height > 0 && i64::from(width) >= 3 * i64::from(height) {
            Self::Wide
        } else {
            Self::Standard
        }
    }
}

impl Desktop {
    pub fn monitor_count(&self) -> usize {
        self.monitors.len()
    }

    pub fn focused_monitor(&self) -> usize {
        self.focused
    }

    /// Workspace shown on `monitor`.
    pub fn workspace_on(&self, monitor: usize) -> Option<usize> {
        Some(self.monitors.get(monitor)?.workspace)
    }

    /// Monitor showing `workspace`, if any.
    pub fn monitor_of_workspace(&self, workspace: usize) -> Option<usize> {
        self.monitors.iter().position(|m| m.workspace == workspace)
    }

    pub(super) fn shown(&self, workspace: usize) -> bool {
        self.monitor_of_workspace(workspace).is_some()
    }

    /// Monitor showing the window `id`, if its workspace is shown.
    pub fn window_monitor(&self, id: u32) -> Option<usize> {
        self.monitor_of_workspace(self.workspace_of(id)?)
    }

    /// Focused window on `monitor`'s workspace.
    pub fn current_on(&self, monitor: usize) -> Option<u32> {
        let space = &self.spaces[self.monitors.get(monitor)?.workspace];

        if space.focus_selection == FocusSelection::Unfocused {
            return None;
        }

        Some(space.windows.get(space.index)?.id)
    }

    /// Moves keyboard focus to another monitor; out-of-range is ignored.
    pub fn focus_monitor(&mut self, monitor: usize) {
        if monitor < self.monitors.len() {
            self.focused = monitor;
        }
    }

    /// Window rectangle while its workspace is shown on any monitor.
    pub fn rect(&self, id: u32) -> Option<Rect> {
        self.monitors
            .iter()
            .flat_map(|m| &self.spaces[m.workspace].windows)
            .find(|w| w.id == id)
            .map(|w| w.rect)
    }

    /// Focuses a window on a shown workspace and its monitor; floating
    /// windows rise to the top of the stack.
    pub fn focus(&mut self, id: u32) {
        let Some(monitor) = self.window_monitor(id) else {
            return;
        };

        self.focused = monitor;
        let space = &mut self.spaces[self.monitors[monitor].workspace];
        let Some(i) = space.windows.iter().position(|w| w.id == id) else {
            return;
        };

        space.focus_selection = FocusSelection::Remembered;

        if space.windows[i].floating {
            space.windows[i..].rotate_left(1);
            space.index = space.windows.len() - 1;
        } else {
            space.index = i;
        }
    }

    /// Activates a workspace: focuses the monitor already showing it, else
    /// shows it on the focused monitor. Out-of-range indices are ignored.
    pub fn switch(&mut self, workspace: usize) {
        if workspace >= WORKSPACES {
            return;
        }

        if let Some(monitor) = self.monitor_of_workspace(workspace) {
            self.focused = monitor;
        } else {
            let monitor = &mut self.monitors[self.focused];
            monitor.workspace = workspace;
            self.fit(workspace, self.monitors[self.focused]);
        }

        let destination = &mut self.spaces[workspace];
        destination.focus_selection = FocusSelection::Remembered;

        if destination.index >= destination.windows.len() {
            destination.index = 0;
        }
    }

    /// Shows a workspace under a held floating window. If it is on another
    /// output, swap the workspaces so the pointer stays over the same pixels.
    pub fn switch_with_move(&mut self, workspace: usize, monitor: usize, id: u32) -> bool {
        let Some(displaced) = self.workspace_on(monitor) else {
            return false;
        };

        let Some(source) = self.workspace_of(id) else {
            return false;
        };

        if workspace >= WORKSPACES || workspace == source || !self.floating(id) {
            return false;
        }

        let mut window = self.spaces[source].remove(id).unwrap();
        window.column = None;
        window.reservation = None;
        window.placed_by_drop = false;

        if let Some(other) = self
            .monitor_of_workspace(workspace)
            .filter(|&other| other != monitor)
        {
            self.monitors[other].workspace = displaced;
            self.monitors[monitor].workspace = workspace;
            self.fit(displaced, self.monitors[other]);
        } else {
            self.monitors[monitor].workspace = workspace;
        }

        self.fit(workspace, self.monitors[monitor]);
        let destination = &mut self.spaces[workspace];
        destination.index = destination.windows.len();
        destination.focus_selection = FocusSelection::Remembered;
        destination.windows.push(window);
        self.focused = monitor;

        true
    }

    /// Moves the focused window to another workspace without following it.
    /// It lands on top of the floating stack if it floats there, else in the
    /// destination layout's next opening slot. Floating windows move along
    /// when the destination is tiled for another area.
    pub fn send(&mut self, workspace: usize) {
        let active = self.active();

        if workspace >= WORKSPACES || workspace == active {
            return;
        }

        let Some(id) = self.current() else {
            return;
        };

        let mut window = self.spaces[active]
            .remove(id)
            .expect("focused window is on the active workspace");
        let old = self.spaces[active].area;
        let destination = &mut self.spaces[workspace];
        window.column = None;
        window.reservation = None;
        window.placed_by_drop = false;
        window.floating |= destination.floating_mode;

        if window.floating && destination.area != old {
            window.rect = relocate(window.rect, old, destination.area);
        }

        destination.index = if window.floating {
            destination.windows.len()
        } else {
            self.layouts[destination.layout].opening_slot(destination.tiled())
        };
        destination.windows.insert(destination.index, window);
        destination.focus_selection = FocusSelection::Remembered;

        self.retile(workspace);

        self.retile(active)
    }

    /// Moves the focused window to the workspace shown on `monitor` and
    /// follows it there.
    pub fn move_to_monitor(&mut self, monitor: usize) {
        let (Some(workspace), Some(id)) = (self.workspace_on(monitor), self.current()) else {
            return;
        };

        self.send(workspace);
        self.focus(id);
    }

    /// Moves floating window `id` onto the workspace shown on `monitor`,
    /// keeping its rectangle, and focuses it there (a window dropped on
    /// another output). Tiled windows and unknown ids are ignored.
    pub fn adopt(&mut self, id: u32, monitor: usize) {
        let (Some(from), Some(to)) = (self.workspace_of(id), self.workspace_on(monitor)) else {
            return;
        };

        if from == to || !self.floating(id) {
            return;
        }

        let window = self.spaces[from]
            .remove(id)
            .expect("workspace_of found the window");
        self.spaces[to].windows.push(window);
        self.retile(from);
        self.focus(id);
    }

    /// Focuses the neighbour monitor toward `direction`, or with `swap`
    /// moves the focused window there. No neighbour: nothing happens.
    pub(super) fn cross(&mut self, direction: Direction, swap: bool) {
        let Some(monitor) = self.neighbor(direction) else {
            return;
        };

        if swap {
            self.move_to_monitor(monitor);
        } else {
            self.focused = monitor;
        }
    }

    /// Nearest monitor whose center lies past the focused monitor's edge
    /// toward `direction`.
    fn neighbor(&self, direction: Direction) -> Option<usize> {
        let from = self.monitors[self.focused].area;
        let center = |r: Rect| (2 * r.x + r.w, 2 * r.y + r.h);
        let (fx, fy) = center(from);

        self.monitors
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != self.focused)
            .filter_map(|(i, monitor)| {
                let (x, y) = center(monitor.area);

                let ahead = match direction {
                    Direction::Left => fx - x,
                    Direction::Right => x - fx,
                    Direction::Up => fy - y,
                    Direction::Down => y - fy,
                };

                let across = match direction {
                    Direction::Left | Direction::Right => (fy - y).abs(),
                    Direction::Up | Direction::Down => (fx - x).abs(),
                };

                (ahead > 0).then_some(((across, ahead), i))
            })
            .min()
            .map(|(_, i)| i)
    }

    /// Drops `monitor` (its output was unplugged). Its workspace stays,
    /// hidden, with its windows. The last monitor is never removed.
    pub fn remove_monitor(&mut self, monitor: usize) {
        if self.monitors.len() < 2 || monitor >= self.monitors.len() {
            return;
        }

        self.monitors.remove(monitor);

        if self.focused > monitor || self.focused == self.monitors.len() {
            self.focused -= 1;
        }
    }

    /// Sets each output's canvas area and logical size after an output change.
    ///
    /// A new monitor shows the lowest workspace no monitor shows. Workspaces
    /// of removed monitors stay, hidden, with their windows; they fit the
    /// focused monitor when shown again.
    pub fn set_monitors(
        &mut self,
        outputs: impl ExactSizeIterator<Item = (Rect, (i32, i32))> + Clone,
    ) {
        assert!(outputs.len() != 0);
        self.monitors.truncate(outputs.len());

        for (area, logical_size) in outputs.clone().skip(self.monitors.len()) {
            let workspace = (0..WORKSPACES)
                .find(|&w| !self.shown(w))
                .expect("more workspaces than monitors");
            self.monitors.push(Monitor {
                area,
                workspace,
                aspect: OutputAspect::for_size(logical_size),
                gap_scale: self.gap_scale,
            });
        }

        self.focused = self.focused.min(self.monitors.len() - 1);

        for (index, (area, logical_size)) in outputs.enumerate() {
            self.monitors[index].aspect = OutputAspect::for_size(logical_size);
            self.set_monitor_area(index, area);
        }
    }
}
