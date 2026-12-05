//! Requests the panel sends for rail clicks: workspace switch, window activate and close.

use super::{Desktop, Toplevel};
use crate::providers::AppWindows;
use wayland_client::protocol::wl_seat::WlSeat;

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
        }

        result
    }

    /// Focuses the app's first window, or the next one when one of them already has focus
    /// (wrapping). `false` when the app has no window.
    pub fn activate_app(&self, ids: &[String]) -> bool {
        let windows = self.matching(ids);

        let next = match windows.iter().position(|window| window.active) {
            Some(active) => windows.get((active + 1) % windows.len()),
            None => windows.first(),
        };

        let (Some(window), Some(seat)) = (next, &self.seat) else {
            return false;
        };

        if let Some(handle) = &window.handle {
            handle.activate(seat);
        }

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
