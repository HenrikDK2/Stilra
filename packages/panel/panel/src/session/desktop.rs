#[path = "desktop/actions.rs"]
mod actions;
#[path = "desktop/launch.rs"]
mod launch;
#[path = "desktop/panel_events.rs"]
mod panel_events;
pub use actions::WindowInfo;
pub(crate) use launch::Launches;

use crate::{
    State,
    providers::{Workspace, Workspaces},
};

use std::collections::HashMap;
use stilra_panel_protocol::panel::wm_panel_v1::{self as panel, WmPanelV1};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, backend::ObjectId, delegate_noop};
use wayland_protocols::ext::workspace::v1::client::{
    ext_workspace_group_handle_v1::ExtWorkspaceGroupHandleV1 as Group,
    ext_workspace_handle_v1::{self as space, ExtWorkspaceHandleV1 as Space},
    ext_workspace_manager_v1::{self as manager, ExtWorkspaceManagerV1 as Manager},
};

use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self as window, ZwlrForeignToplevelHandleV1 as Window},
    zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1 as WindowManager,
};

/// A window handle of the foreign-toplevel protocol.
pub type WindowHandle = Window;

#[derive(Default)]
struct Toplevel {
    app: String,
    title: String,
    active: bool,
    minimized: bool,
    handle: Option<Window>,
    /// Order the window appeared in; app tiles list apps by it.
    seq: u64,
}

/// A workspace handle with its parsed index and state flags.
#[derive(Default)]
struct SpaceSlot {
    handle: Option<Space>,
    index: Option<usize>,
    flags: u32,
}

/// Desktop snapshots published at each protocol's done boundary.
#[derive(Default)]
pub struct Desktop {
    pub(crate) launches: Launches,
    spaces: HashMap<ObjectId, SpaceSlot>,
    manager: Option<Manager>,
    seat: Option<wayland_client::protocol::wl_seat::WlSeat>,
    next_seq: u64,
    committed: [Option<Workspace>; 10],
    pending_windows: HashMap<ObjectId, Toplevel>,
    windows: HashMap<ObjectId, Toplevel>,
    pub(crate) window_icons: panel_events::WindowIcons,
    pending_modes: [bool; 10],
    pub modes: [bool; 10],
    pending_workspace: usize,
    pending_sketch: [Vec<stilra_ui::Rect>; 10],
    pub sketch: [Vec<stilra_ui::Rect>; 10],
    /// App ID of the window announced last, which an urgent event refers to.
    last_app: String,
    pending_urgent: [Vec<String>; 10],
    /// Per workspace: app IDs of windows that asked for attention.
    urgent: [Vec<String>; 10],
    changed_sketch: [bool; 10],
    pub changed: bool,
    pub layout: Option<crate::widgets::status::LayoutLabel>,
    layout_switchable: bool,
    pub layout_changed: bool,
}

impl Desktop {
    pub(crate) fn active_number(&self) -> Option<usize> {
        (0..10)
            .find(|&i| self.workspace(i) == Workspace::Active)
            .map(|i| i + 1)
    }

    /// Open windows eligible for the dock.
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    fn remove_window(&mut self, id: &ObjectId) {
        if let Some(window) = self.windows.remove(id) {
            self.window_icons.changed = true;
            self.prune_running_image(&window.app);
            self.changed = true;
        }
    }
}

/// System-owned prompts use their own focus and dismissal paths.
fn dock_eligible(app_id: &str) -> bool {
    !matches!(
        app_id,
        "stilra-polkit" | "stilra-network-secret" | "stilra-ssh-askpass"
    )
}

impl Workspaces for Desktop {
    fn workspace(&self, index: usize) -> Workspace {
        match self.committed[index].unwrap_or(Workspace::Empty) {
            Workspace::Occupied if !self.urgent[index].is_empty() => Workspace::Urgent,
            state => state,
        }
    }
}

impl Desktop {
    /// Workspace numbers (1..=10) the switcher shows: every occupied or active one, plus
    /// the lowest empty one as the slot to go to a new workspace.
    pub fn visible_workspaces(&self) -> Vec<usize> {
        let mut numbers: Vec<usize> = (0..10)
            .filter(|&index| self.workspace(index) != Workspace::Empty)
            .map(|index| index + 1)
            .collect();

        if let Some(empty) = (0..10).find(|&index| self.workspace(index) == Workspace::Empty) {
            numbers.push(empty + 1);
            numbers.sort_unstable();
        }

        numbers
    }
}

delegate_noop!(State: ignore Group);

impl Dispatch<Manager, ()> for State {
    wayland_client::event_created_child!(State, Manager, [0 => (Group, ()), 1 => (Space, ())]);

    fn event(
        state: &mut Self,
        _: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, manager::Event::Done | manager::Event::Finished) {
            let desktop = &mut state.desktop;
            desktop.committed.fill(None);

            if matches!(event, manager::Event::Done) {
                for slot in desktop.spaces.values() {
                    let (Some(index), flags) = (slot.index, slot.flags) else {
                        continue;
                    };

                    desktop.committed[index] = Some(if flags & space::State::Active.bits() != 0 {
                        Workspace::Active
                    } else if flags & space::State::Hidden.bits() != 0 {
                        Workspace::Empty
                    } else {
                        Workspace::Occupied
                    });
                }
            }

            desktop.changed = true;
        }
    }
}

impl Dispatch<Space, ()> for State {
    fn event(
        state: &mut Self,
        handle: &Space,
        event: space::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let spaces = &mut state.desktop.spaces;
        spaces.entry(handle.id()).or_default().handle = Some(handle.clone());

        match event {
            space::Event::Name { name } => {
                spaces.entry(handle.id()).or_default().index = name
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=10).contains(n))
                    .map(|n| n - 1)
            }
            space::Event::State { state } => {
                spaces.entry(handle.id()).or_default().flags = state.into()
            }
            space::Event::Removed => {
                spaces.remove(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WindowManager, ()> for State {
    wayland_client::event_created_child!(State, WindowManager, [0 => (Window, ())]);

    fn event(
        _: &mut Self,
        _: &WindowManager,
        _: <WindowManager as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<Window, ()> for State {
    fn event(
        state: &mut Self,
        handle: &Window,
        event: window::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let desktop = &mut state.desktop;

        match event {
            window::Event::AppId { app_id } => {
                let seq = desktop.next_seq;
                let pending = desktop.pending_windows.entry(handle.id()).or_default();

                if pending.handle.is_none() {
                    pending.handle = Some(handle.clone());
                    pending.seq = seq;
                    desktop.next_seq += 1;
                }

                pending.app = app_id
            }
            window::Event::Title { title } => {
                desktop
                    .pending_windows
                    .entry(handle.id())
                    .or_default()
                    .title = title;
            }
            window::Event::State { state } => {
                let pending = desktop.pending_windows.entry(handle.id()).or_default();
                let flags = state.as_chunks::<4>().0;
                pending.active = flags.contains(&(window::State::Activated as u32).to_ne_bytes());
                pending.minimized =
                    flags.contains(&(window::State::Minimized as u32).to_ne_bytes());
            }
            window::Event::Done => {
                let pending = desktop.pending_windows.entry(handle.id()).or_default();

                if !dock_eligible(&pending.app) {
                    desktop.remove_window(&handle.id());
                    return;
                }

                let committed = desktop.windows.entry(handle.id()).or_default();
                desktop.window_icons.changed |= committed.app != pending.app;

                if committed.app.is_empty() {
                    desktop.launches.mapped_app(&pending.app);
                }

                let previous_app = (committed.app != pending.app)
                    .then(|| std::mem::replace(&mut committed.app, pending.app.clone()));
                committed.title.clone_from(&pending.title);
                committed.active = pending.active;
                committed.minimized = pending.minimized;
                committed.handle.clone_from(&pending.handle);
                committed.seq = pending.seq;

                if let Some(app) = previous_app.filter(|app| !app.is_empty()) {
                    desktop.prune_running_image(&app);
                }

                desktop.changed = true;
            }
            window::Event::Closed => {
                desktop.pending_windows.remove(&handle.id());
                desktop.remove_window(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
    }
}

pub fn bind(
    state: &mut State,
    registry: &wayland_client::protocol::wl_registry::WlRegistry,
    name: u32,
    interface: &str,
    version: u32,
    queue: &QueueHandle<State>,
) {
    match interface {
        "ext_workspace_manager_v1" => {
            state.desktop.manager = Some(registry.bind::<Manager, _, _>(name, 1, queue, ()));
        }
        "zwlr_foreign_toplevel_manager_v1" => {
            registry.bind::<WindowManager, _, _>(name, version.min(3), queue, ());
        }
        "wm_panel_v1" => {
            state.panel = Some(registry.bind::<WmPanelV1, _, _>(
                name,
                version.min(WmPanelV1::interface().version),
                queue,
                (),
            ));
        }
        _ => {}
    }
}
