mod actions;
mod cycle;
mod focus;
mod launch;
mod panel_events;
mod pending;
mod spaces;
pub use actions::WindowInfo;
pub(crate) use launch::Launches;
use spaces::{OutputGroup, SpaceSlot};

use crate::{
    State,
    status::providers::{Workspace, Workspaces},
};

use std::collections::HashMap;
use stilra_wlclient::OutputId;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::{self as panel, WmPanelV1};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, backend::ObjectId};
use wayland_protocols::ext::workspace::v1::client::{
    ext_workspace_group_handle_v1::{self as group, ExtWorkspaceGroupHandleV1 as Group},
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
struct Toplevel<Text = String> {
    app: Text,
    title: Text,
    active: bool,
    minimized: bool,
    handle: Option<Window>,
    /// Order the window appeared in; app tiles list apps by it.
    seq: u64,
}

/// Changes that can update individual marks without rebuilding the dock plan.
#[derive(Default)]
pub(crate) struct RailUpdates {
    pub layout: bool,
    pub brightness: bool,
    pub focus: bool,
}

/// Desktop snapshots published at each protocol's done boundary.
#[derive(Default)]
pub struct Desktop {
    pub(crate) launches: Launches,
    spaces: HashMap<ObjectId, SpaceSlot>,
    groups: HashMap<ObjectId, OutputGroup>,
    manager: Option<Manager>,
    seat: Option<wayland_client::protocol::wl_seat::WlSeat>,
    next_seq: u64,
    committed: [Option<Workspace>; 10],
    /// Output each workspace is on, as of the last commit.
    homes: [Option<OutputId>; 10],
    pending_windows: HashMap<ObjectId, Toplevel<Option<String>>>,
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
    pub layout: Option<crate::rail::widgets::status::LayoutLabel>,
    layout_switchable: bool,
    pub(crate) updates: RailUpdates,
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

                pending.app = Some(app_id)
            }
            window::Event::Title { title } => {
                desktop
                    .pending_windows
                    .entry(handle.id())
                    .or_default()
                    .title = Some(title);
            }
            window::Event::State { state } => {
                let pending = desktop.pending_windows.entry(handle.id()).or_default();
                let flags = state.as_chunks::<4>().0;
                pending.active = flags.contains(&(window::State::Activated as u32).to_ne_bytes());
                pending.minimized =
                    flags.contains(&(window::State::Minimized as u32).to_ne_bytes());
            }
            window::Event::Done => {
                // Titles are read on demand except by open previews and app menus.
                if desktop.commit_window(handle.id())
                    && state.screens.iter().any(|(_, screen)| {
                        screen.previews.is_some()
                            || screen
                                .app_menu
                                .as_ref()
                                .is_some_and(|menu| menu.key.is_some())
                    })
                {
                    desktop.changed = true;
                }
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

#[cfg(test)]
mod panel_tests;
