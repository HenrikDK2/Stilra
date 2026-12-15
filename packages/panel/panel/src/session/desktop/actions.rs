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

        for window in self.matching_windows(ids) {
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
        let windows = self.ordered_matches(ids);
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
        self.ordered_matches(ids)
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
        for window in self.ordered_matches(ids) {
            if let Some(handle) = &window.handle {
                handle.close();
            }
        }
    }

    /// Asks the compositor to close the app's focused window.
    pub fn close_focused(&self, ids: &[String]) {
        let focused = self
            .ordered_matches(ids)
            .into_iter()
            .find(|window| window.active);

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

    fn matching_windows(&self, ids: &[String]) -> impl Iterator<Item = &Toplevel> {
        self.windows
            .values()
            .filter(move |window| ids.contains(&window.app))
    }

    /// Keep opening order for menus, previews and window actions.
    fn ordered_matches(&self, ids: &[String]) -> Vec<&Toplevel> {
        let mut windows: Vec<_> = self.matching_windows(ids).collect();
        windows.sort_by_key(|window| window.seq);

        windows
    }
}

#[test]
fn dock_totals_include_aliases_and_previews_keep_opening_order() {
    use std::os::unix::net::UnixStream;
    use wayland_client::{Connection, Proxy, backend::ObjectId};

    // Two distinct map keys without a running compositor.
    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let mut desktop = Desktop::default();
    let ids = [String::from("foot"), String::from("footclient")];
    desktop.urgent[3].push(ids[1].clone());

    for (index, key) in [ObjectId::null(), connection.display().id()]
        .into_iter()
        .enumerate()
    {
        desktop.windows.insert(
            key,
            Toplevel {
                app: ids[index].clone(),
                active: index == 0,
                minimized: index == 1,
                seq: u64::from(index == 0),
                ..Default::default()
            },
        );
    }

    let totals = desktop.windows_matching(&ids);
    assert_eq!((totals.count, totals.minimized), (2, 1));
    assert!(totals.focused && totals.urgent);
    let single = desktop.windows_matching(&ids[..1]);
    assert_eq!((single.count, single.minimized), (1, 0));
    assert!(single.focused && !single.urgent);
    let windows = desktop.app_windows(&ids);
    assert!(windows[0].minimized && windows[1].active);
}

#[test]
fn switcher_keeps_the_first_empty_workspace_in_number_order() {
    let mut desktop = Desktop::default();
    assert_eq!(desktop.visible_workspaces(), [1]);

    desktop.committed[0] = Some(Workspace::Active);
    desktop.committed[3] = Some(Workspace::Occupied);
    desktop.urgent[3].push("foot".into());
    desktop.committed[9] = Some(Workspace::Occupied);
    assert!(desktop.workspace(3) == Workspace::Urgent);
    assert_eq!(desktop.visible_workspaces(), [1, 2, 4, 10]);

    desktop.committed.fill(Some(Workspace::Occupied));
    assert_eq!(
        desktop.visible_workspaces(),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
}
