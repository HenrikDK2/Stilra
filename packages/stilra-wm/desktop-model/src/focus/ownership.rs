//! Which monitor may show a workspace, and which one a monitor gets when it connects,
//! returns, or has to give one up.

use super::{Desktop, Monitor, OutputAspect, WORKSPACES, WorkspaceSet};
use crate::{config::WorkspaceMode, layout::Rect};

/// One connected monitor, as the compositor hands the whole list to the model.
#[derive(Clone, Copy)]
pub struct ConnectedMonitor {
    /// Stays the same while the monitor is away.
    pub id: u32,
    /// Full rectangle in the packed canvas.
    pub area: Rect,
    /// Full rectangle in the user's logical output layout.
    pub logical: Rect,
    /// `output NAME { workspaces }`.
    pub workspaces: WorkspaceSet,
}

/// How workspaces are divided between monitors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceRules {
    pub mode: WorkspaceMode,
    /// The primary monitor among the connected ones.
    pub primary: u32,
    /// `primary = yes` chose it; it did not just stand in.
    pub primary_chosen: bool,
    /// Every workspace some monitor lists, also one that is not connected.
    pub listed: WorkspaceSet,
}

/// A monitor of this session, connected or away. Its place in the list is its number.
pub(super) struct KnownMonitor {
    id: u32,
    /// Workspaces it showed, the latest first.
    history: Vec<usize>,
}

impl Desktop {
    /// Number of `monitor`, from 1. It keeps the number while it is away.
    pub fn monitor_number(&self, monitor: usize) -> Option<usize> {
        let id = self.monitors.get(monitor)?.id;

        Some(self.known.iter().position(|known| known.id == id)? + 1)
    }

    /// The connected monitor that owns `workspace`.
    pub(super) fn owner(&self, workspace: usize) -> Option<usize> {
        self.monitors
            .iter()
            .position(|monitor| monitor.owned.contains(workspace))
    }

    /// The monitor `workspace` opens on: its owner, else the one that shows it, else the
    /// focused one.
    pub fn opens_on(&self, workspace: usize) -> usize {
        self.owner(workspace)
            .or_else(|| self.monitor_of_workspace(workspace))
            .unwrap_or(self.focused)
    }

    /// Takes the full list of connected monitors after any change to it or to the rules.
    /// Returns the ids of those that cannot show anything, because the monitors with lower
    /// numbers show every workspace. They are no monitors of the model. An empty list, as
    /// with a closed lid and no other monitor, changes nothing.
    ///
    /// Windows stay on their workspaces. A monitor keeps what it shows unless another one
    /// owns that. A monitor that returns gets the workspace it showed before. The rest
    /// get one of their own, else the lowest one that is free. Focus on a monitor that
    /// left goes to the nearest one.
    #[must_use]
    pub fn connect_monitors(
        &mut self,
        connected: &[ConnectedMonitor],
        rules: &WorkspaceRules,
    ) -> Vec<u32> {
        if connected.is_empty() {
            return Vec::new();
        }

        let startup = self.known.is_empty();

        if startup {
            // The model starts with one monitor before the outputs are known.
            self.monitors[0].id = connected[0].id;
        }

        self.number(connected, rules);
        let (connected, left_out) = self.admit(connected);
        let connected = connected.as_slice();
        let focused = self.focus_after(connected);
        let before = std::mem::take(&mut self.monitors);
        let mut stayed = Vec::with_capacity(connected.len());

        for monitor in connected {
            let old = before.iter().find(|old| old.id == monitor.id).copied();
            stayed.push(old.is_some());
            let mut placed = old.unwrap_or_else(|| Monitor::unplaced(monitor, self.gap_scale));
            placed.logical = monitor.logical;
            placed.aspect = OutputAspect::for_size((monitor.logical.w, monitor.logical.h));
            placed.owned = WorkspaceSet::default();
            self.monitors.push(placed);
        }

        self.focused = focused;

        if startup {
            let primary = connected.iter().position(|m| m.id == rules.primary);
            self.focused = primary.unwrap_or(focused);
        }

        self.divide(connected, rules);

        if startup && let Some(own) = self.monitors[0].owned.iter().next() {
            self.show(0, own);
        }

        self.settle(&stayed);

        for (index, monitor) in connected.iter().enumerate() {
            self.set_monitor_area(index, monitor.area);
        }

        left_out
    }

    /// Splits off the monitors beyond one per workspace, the highest numbers first.
    fn admit(&self, connected: &[ConnectedMonitor]) -> (Vec<ConnectedMonitor>, Vec<u32>) {
        let mut by_number: Vec<_> = self
            .known
            .iter()
            .map(|known| known.id)
            .filter(|&id| connected.iter().any(|monitor| monitor.id == id))
            .collect();
        let left_out = by_number.split_off(by_number.len().min(WORKSPACES));
        let mut admitted = connected.to_vec();
        admitted.retain(|monitor| !left_out.contains(&monitor.id));

        (admitted, left_out)
    }

    /// Numbers monitors in the order they connected, at startup from left to right, with
    /// the primary one first. Later only `primary = yes` moves a monitor to the front.
    fn number(&mut self, connected: &[ConnectedMonitor], rules: &WorkspaceRules) {
        let startup = self.known.is_empty();
        let mut new: Vec<_> = connected
            .iter()
            .filter(|monitor| self.known.iter().all(|known| known.id != monitor.id))
            .collect();

        if startup {
            // perf-ok: stable order matters (equal positions keep config order)
            new.sort_by_key(|monitor| (monitor.logical.x, monitor.logical.y));
        }

        self.known.extend(new.into_iter().map(|monitor| {
            let shown = self.monitors.iter().find(|old| old.id == monitor.id);

            KnownMonitor {
                id: monitor.id,
                history: shown.map(|old| old.workspace).into_iter().collect(),
            }
        }));

        if (startup || rules.primary_chosen)
            && let Some(primary) = self
                .known
                .iter()
                .position(|known| known.id == rules.primary)
        {
            self.known[..=primary].rotate_right(1);
        }
    }

    /// Gives each monitor the workspaces it lists, else in numbered mode the one with its
    /// number, unless some monitor lists that.
    fn divide(&mut self, connected: &[ConnectedMonitor], rules: &WorkspaceRules) {
        for (index, monitor) in connected.iter().enumerate() {
            let mut owned = WorkspaceSet::default();

            for workspace in monitor.workspaces.iter() {
                // Two equal monitors can share a block; the first one has it.
                if self.owner(workspace).is_none() {
                    owned.insert(workspace);
                }
            }

            if rules.mode == WorkspaceMode::Numbered
                && monitor.workspaces.is_empty()
                && let Some(number) = self.monitor_number(index)
                && number <= WORKSPACES
                && !rules.listed.contains(number - 1)
            {
                owned.insert(number - 1);
            }

            self.monitors[index].owned = owned;
        }
    }

    /// Gives a workspace to every monitor that has none it may show. `stayed` tells which
    /// ones were connected before.
    fn settle(&mut self, stayed: &[bool]) {
        let mut taken = WorkspaceSet::default();
        let mut unplaced = Vec::new();

        for (index, (monitor, &stayed)) in self.monitors.iter().zip(stayed).enumerate() {
            let kept = stayed && self.owner(monitor.workspace).is_none_or(|o| o == index);

            if kept {
                taken.insert(monitor.workspace);
            } else {
                unplaced.push(index);
            }
        }

        // What a monitor showed before comes ahead of what is merely free for another.
        unplaced.retain(|&index| {
            let Some(workspace) = self.shown_before(index, taken) else {
                return true;
            };

            taken.insert(workspace);
            self.show(index, workspace);
            false
        });

        for index in unplaced {
            if let Some(workspace) = self.unshown(index, taken) {
                taken.insert(workspace);
                self.show(index, workspace);
            }
        }
    }

    /// The last workspace `monitor` showed that is not `taken` and that it may show.
    fn shown_before(&self, monitor: usize, taken: WorkspaceSet) -> Option<usize> {
        self.history(monitor).iter().copied().find(|&workspace| {
            !taken.contains(workspace) && self.owner(workspace).is_none_or(|o| o == monitor)
        })
    }

    /// The best workspace outside `taken` for a monitor without a usable history: one of
    /// its own, else one nobody owns. Without either it borrows one, so that no list in
    /// the config leaves a monitor dark. `None` when all are taken.
    fn unshown(&self, monitor: usize, taken: WorkspaceSet) -> Option<usize> {
        let free = || (0..WORKSPACES).filter(|&workspace| !taken.contains(workspace));

        free()
            .find(|&workspace| self.owner(workspace) == Some(monitor))
            .or_else(|| free().find(|&workspace| self.owner(workspace).is_none()))
            .or_else(|| {
                self.history(monitor)
                    .iter()
                    .copied()
                    .find(|&w| !taken.contains(w))
            })
            .or_else(|| free().next_back())
    }

    fn history(&self, monitor: usize) -> &[usize] {
        let id = self.monitors[monitor].id;

        self.known
            .iter()
            .find(|known| known.id == id)
            .map_or(&[], |known| &known.history)
    }

    /// Shows `workspace` on `monitor` without fitting it, and remembers that.
    pub(super) fn show(&mut self, monitor: usize, workspace: usize) {
        let shown = &mut self.monitors[monitor];
        shown.workspace = workspace;
        let id = shown.id;

        if let Some(known) = self.known.iter_mut().find(|known| known.id == id) {
            known.history.retain(|&earlier| earlier != workspace);
            known.history.insert(0, workspace);
        }
    }

    /// Finds another workspace for `monitor`, whose own one went elsewhere.
    pub(super) fn show_another(&mut self, monitor: usize) {
        let mut taken = WorkspaceSet::default();

        for (index, other) in self.monitors.iter().enumerate() {
            if index != monitor {
                taken.insert(other.workspace);
            }
        }

        if let Some(workspace) = self
            .shown_before(monitor, taken)
            .or_else(|| self.unshown(monitor, taken))
        {
            self.show(monitor, workspace);
            self.fit(workspace, self.monitors[monitor]);
        }
    }

    /// Index in `connected` that has the focus: the focused monitor, or the nearest one
    /// when it left.
    fn focus_after(&self, connected: &[ConnectedMonitor]) -> usize {
        let focused = &self.monitors[self.focused];

        connected
            .iter()
            .position(|monitor| monitor.id == focused.id)
            .or_else(|| {
                (0..connected.len())
                    .min_by_key(|&index| distance(focused.logical, connected[index].logical))
            })
            .unwrap_or(0)
    }
}

impl Monitor {
    /// A monitor that does not show a workspace yet.
    fn unplaced(monitor: &ConnectedMonitor, gap_scale: u32) -> Self {
        Self {
            id: monitor.id,
            owned: WorkspaceSet::default(),
            area: monitor.area,
            logical: monitor.logical,
            workspace: 0,
            aspect: OutputAspect::default(),
            gap_scale,
        }
    }
}

/// Orders rectangles by the gap to `from`, then by how far apart the centers are.
fn distance(from: Rect, to: Rect) -> (i64, i64) {
    let gap = |a: i32, a_size: i32, b: i32, b_size: i32| {
        let (a, b) = (i64::from(a), i64::from(b));
        (b - a - i64::from(a_size))
            .max(a - b - i64::from(b_size))
            .max(0)
    };
    let center = |start: i32, size: i32| 2 * i64::from(start) + i64::from(size);
    let square = |x: i64, y: i64| x * x + y * y;

    (
        square(
            gap(from.x, from.w, to.x, to.w),
            gap(from.y, from.h, to.y, to.h),
        ),
        square(
            center(from.x, from.w) - center(to.x, to.w),
            center(from.y, from.h) - center(to.y, to.h),
        ),
    )
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
pub(super) mod tests;
