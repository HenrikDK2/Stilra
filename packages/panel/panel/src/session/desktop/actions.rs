//! Requests the panel sends for rail clicks: workspace switch, window activate and close.

use super::{Desktop, Toplevel, Window};
use crate::providers::{AppWindows, Workspace, Workspaces};
use wayland_client::protocol::wl_seat::WlSeat;

/// One window of an app as the menu lists it.
#[derive(Clone)]
pub struct WindowInfo {
    pub handle: Option<Window>,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}

impl Desktop {
    pub fn set_seat(&mut self, seat: WlSeat) {
        self.seat = Some(seat);
    }

    /// Asks the compositor for workspace `number` (1..=10). The state events that follow
    /// update the rail; nothing changes locally.
    pub fn switch_workspace(&self, number: usize) {
        let Some(manager) = &self.manager else { return };

        let slot = self
            .spaces
            .values()
            .find(|slot| slot.index == Some(number - 1));

        if let Some(handle) = slot.and_then(|slot| slot.handle.as_ref()) {
            handle.activate();
            manager.commit();
        }
    }

    /// Goes to the next (`forward`) or previous workspace the switcher shows; stays at the
    /// ends.
    pub fn step_workspace(&self, forward: bool) {
        let shown = self.visible_workspaces();
        let active = shown
            .iter()
            .position(|&number| self.workspace(number - 1) == Workspace::Active);

        let target = match active {
            Some(position) if forward => shown.get(position + 1),
            Some(position) => position.checked_sub(1).and_then(|before| shown.get(before)),
            None => shown.first(),
        };

        if let Some(&number) = target {
            self.switch_workspace(number);
        }
    }

    /// Distinct window app IDs, in the order their first window appeared.
    pub fn app_ids(&self) -> Vec<&str> {
        let mut windows: Vec<&Toplevel> = self.windows.values().collect();
        windows.sort_by_key(|window| window.seq);

        let mut ids: Vec<&str> = Vec::new();

        for window in windows {
            if !window.app.is_empty() && !ids.contains(&window.app.as_str()) {
                ids.push(&window.app);
            }
        }

        ids
    }

    /// Windows of an app tile: every window whose app ID is in `ids`.
    pub fn windows_matching(&self, ids: &[String]) -> AppWindows {
        let mut result = AppWindows::default();

        for window in self.matching(ids) {
            result.focused |= window.active;
            result.count += 1;
            result.minimized += usize::from(window.minimized);
        }

        result.urgent = self.urgent.iter().flatten().any(|app| ids.contains(app));

        result
    }

    /// Focuses the app's first window, or the next one when one of them already has focus
    /// (wrapping). `false` when the app has no window.
    pub fn activate_app(&self, ids: &[String]) -> bool {
        self.cycle_app(ids, true)
    }

    /// Focuses the app's first window, or the one after (`forward`) or before the focused
    /// one, wrapping. `false` when the app has no window.
    pub fn cycle_app(&self, ids: &[String], forward: bool) -> bool {
        let windows = self.matching(ids);
        let count = windows.len();

        let target = match windows.iter().position(|window| window.active) {
            Some(active) if forward => windows.get((active + 1) % count),
            Some(active) => windows.get((active + count - 1) % count),
            None => windows.first(),
        };

        let (Some(window), Some(seat)) = (target, &self.seat) else {
            return false;
        };

        if let Some(handle) = &window.handle {
            handle.activate(seat);
        }

        true
    }

    /// Windows of an app with their titles, in opening order.
    pub fn app_windows(&self, ids: &[String]) -> Vec<WindowInfo> {
        self.matching(ids)
            .into_iter()
            .map(|window| WindowInfo {
                handle: window.handle.clone(),
                title: window.title.clone(),
                active: window.active,
                minimized: window.minimized,
            })
            .collect()
    }

    /// Asks the compositor to close every window of the app.
    pub fn close_app(&self, ids: &[String]) {
        for window in self.matching(ids) {
            if let Some(handle) = &window.handle {
                handle.close();
            }
        }
    }

    /// Asks the compositor to close the app's focused window.
    pub fn close_focused(&self, ids: &[String]) {
        let focused = self.matching(ids).into_iter().find(|window| window.active);

        if let Some(handle) = focused.and_then(|window| window.handle.as_ref()) {
            handle.close();
        }
    }

    /// Focuses one window.
    pub fn activate_window(&self, handle: &Window) {
        if let Some(seat) = &self.seat {
            handle.activate(seat);
        }
    }

    /// Focuses the player's window when its app ID or track title identifies it.
    pub fn focus_player(&self, app_id: &str, title: &str) -> bool {
        let app_id = app_id.strip_suffix(".desktop").unwrap_or(app_id);

        if app_id.is_empty() {
            return false;
        }

        let mut windows = self
            .windows
            .values()
            .filter(|window| window.app.eq_ignore_ascii_case(app_id));
        let Some(first) = windows.next() else {
            return false;
        };

        let target = if let Some(second) = windows.next() {
            let mut matching = [first, second]
                .into_iter()
                .chain(windows)
                .filter(|window| !title.is_empty() && window.title.contains(title));
            matching.next().filter(|_| matching.next().is_none())
        } else {
            Some(first)
        };

        let Some(handle) = target.and_then(|window| window.handle.as_ref()) else {
            return false;
        };

        let Some(seat) = &self.seat else { return false };
        handle.activate(seat);

        true
    }

    /// Windows whose app ID is in `ids`, in opening order.
    fn matching(&self, ids: &[String]) -> Vec<&Toplevel> {
        let mut windows: Vec<&Toplevel> = self
            .windows
            .values()
            .filter(|window| ids.contains(&window.app))
            .collect();
        windows.sort_by_key(|window| window.seq);

        windows
    }
}
