//! Requests the panel sends for rail clicks: workspace switch, window activate and close.

use super::{Desktop, Toplevel, Window};
use crate::providers::{AppWindows, Workspace};
use std::collections::HashSet;
use stilra_wlclient::OutputId;
use wayland_client::protocol::wl_seat::WlSeat;

/// One window of an app as the menu lists it.
#[derive(Clone, PartialEq)]
pub struct WindowInfo {
    pub handle: Option<Window>,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}

/// Keep the common one- and two-name tiles allocation-free. Larger alias
/// groups share one index across window, urgency and focus checks.
pub(super) enum AppIds<'a> {
    One(&'a str),
    Pair(&'a str, &'a str),
    Group(HashSet<&'a str>),
}

impl<'a> AppIds<'a> {
    pub(super) fn new(ids: &'a [String]) -> Self {
        match ids {
            [one] => Self::One(one),
            [one, two] => Self::Pair(one, two),
            _ => Self::Group(ids.iter().map(String::as_str).collect()),
        }
    }

    fn includes(&self, app: &str) -> bool {
        match self {
            Self::One(one) => app == *one,
            Self::Pair(one, two) => app == *one || app == *two,
            Self::Group(index) => index.contains(app),
        }
    }
}

impl Desktop {
    pub fn clear_seat(&mut self) {
        self.seat = None;
    }

    pub fn set_seat(&mut self, seat: WlSeat) {
        self.seat = Some(seat);
    }

    /// Asks the compositor to open workspace `number` (1..=10) on `output`. One that is
    /// tied to another output, or shown there, opens there. The state events that follow
    /// update the rail; nothing changes locally.
    pub fn switch_workspace(&self, number: usize, output: OutputId) {
        let Some(manager) = &self.manager else { return };

        let slot = self
            .spaces
            .values()
            .find(|slot| slot.index == Some(number - 1));

        if let Some(handle) = slot.and_then(|slot| slot.handle.as_ref()) {
            let group = self
                .groups
                .values()
                .find(|group| group.output == Some(output));

            if let Some(group) = group {
                handle.assign(&group.handle);
            }

            handle.activate();
            manager.commit();
        }
    }

    /// Goes to the next (`forward`) or previous workspace the switcher shows; stays at the
    /// ends.
    pub fn step_workspace(&self, forward: bool, output: OutputId) {
        let shown = self.visible_workspaces();
        let active = shown
            .iter()
            .position(|&number| self.workspace_on(Some(output), number - 1) == Workspace::Active);

        let target = match active {
            Some(position) if forward => shown.get(position + 1),
            Some(position) => position.checked_sub(1).and_then(|before| shown.get(before)),
            None => shown.first(),
        };

        if let Some(&number) = target {
            self.switch_workspace(number, output);
        }
    }

    /// Distinct window app IDs, in the order their first window appeared.
    pub fn app_ids(&self) -> Vec<&str> {
        let mut windows: Vec<&Toplevel> = self.windows.values().collect();
        windows.sort_by_key(|window| window.seq);

        let mut ids: Vec<&str> = Vec::new();
        let mut seen = HashSet::new();

        for window in windows {
            if !window.app.is_empty() && seen.insert(window.app.as_str()) {
                ids.push(&window.app);
            }
        }

        ids
    }

    /// Windows of an app tile: every window whose app ID is in `ids`.
    pub fn windows_matching(&self, ids: &[String]) -> AppWindows {
        let ids = AppIds::new(ids);
        let mut result = AppWindows::default();

        for window in self.matching_windows(&ids) {
            result.focused |= window.active;
            result.count += 1;
            result.minimized += usize::from(window.minimized);
        }

        result.urgent = self.urgent.iter().flatten().any(|app| ids.includes(app));

        result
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
        // First active window in opening order, without sorting every match.
        let focused = self
            .matching_windows(&AppIds::new(ids))
            .filter(|window| window.active)
            .min_by_key(|window| window.seq);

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

    pub(super) fn matching_windows<'a>(
        &'a self,
        ids: &AppIds<'_>,
    ) -> impl Iterator<Item = &'a Toplevel> {
        self.windows
            .values()
            .filter(move |window| ids.includes(&window.app))
    }

    /// Keep opening order for menus, previews and window actions.
    fn ordered_matches(&self, ids: &[String]) -> Vec<&Toplevel> {
        let mut windows: Vec<_> = self.matching_windows(&AppIds::new(ids)).collect();
        windows.sort_by_key(|window| window.seq);

        windows
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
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

    let expanded = [
        ids[1].clone(),
        "unused".into(),
        ids[0].clone(),
        ids[1].clone(),
    ];
    assert!(desktop.windows_matching(&expanded) == totals);
    assert!(desktop.windows_matching(&[]) == AppWindows::default());
    let windows = desktop.app_windows(&ids);
    assert!(desktop.app_windows(&expanded) == windows);
    assert!(windows[0].minimized && windows[1].active);
    assert_eq!(desktop.app_ids(), ["footclient", "foot"]);
}

#[test]
fn switcher_keeps_the_first_empty_workspace_in_number_order() {
    let mut desktop = Desktop::default();
    assert_eq!(desktop.visible_workspaces(), [1]);

    desktop.committed[0] = Some(Workspace::Active);
    desktop.committed[3] = Some(Workspace::Occupied);
    desktop.urgent[3].push("foot".into());
    desktop.committed[9] = Some(Workspace::Occupied);
    assert!(desktop.workspace_on(None, 3) == Workspace::Urgent);
    assert_eq!(desktop.visible_workspaces(), [1, 2, 4, 10]);

    desktop.committed.fill(Some(Workspace::Occupied));
    assert_eq!(
        desktop.visible_workspaces(),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
}

#[test]
fn a_workspace_another_monitor_shows_is_not_the_active_one_here() {
    let mut desktop = Desktop::default();
    desktop.committed[..3].fill(Some(Workspace::Active));
    desktop.homes[..2].copy_from_slice(&[Some(7), Some(9)]);
    let states = |desktop: &Desktop, output| [0, 1, 2].map(|i| desktop.workspace_on(output, i));
    let (active, occupied) = (Workspace::Active, Workspace::Occupied);
    assert!(states(&desktop, Some(7)) == [active, occupied, active]);
    // The compositor has not said yet which output shows what.
    assert!(states(&desktop, None) == [active; 3]);
    desktop.urgent[0].push("foot".into());
    assert!(states(&desktop, Some(9)) == [Workspace::Urgent, active, active]);
}

impl Desktop {
    pub fn attached_seat(&self) -> Option<&WlSeat> {
        self.seat.as_ref()
    }
}
