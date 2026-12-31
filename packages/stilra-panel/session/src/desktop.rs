pub mod actions;
mod cycle;
pub mod launch;
pub mod panel_events;
pub mod pending;
pub mod spaces;
pub use actions::WindowInfo;
pub use cycle::TestPendingUpdate;
pub use launch::Launches;
pub use panel_events::{WindowIcons, show_output};
use spaces::{OutputGroup, SpaceSlot};

use crate::providers::{LayoutLabel, Workspace, Workspaces};

use std::collections::HashMap;
use stilra_wlclient::OutputId;
use wayland_client::{Proxy, backend::ObjectId};

/// Re-exports of Wayland protocol types for the composition root's `Dispatch` wiring.
pub mod wire {
    pub use stilra_wlclient::panel_protocol::panel::wm_panel_v1 as panel;
    pub use wayland_protocols::ext::workspace::v1::client::{
        ext_workspace_group_handle_v1::{self as group, ExtWorkspaceGroupHandleV1 as Group},
        ext_workspace_handle_v1::{self as space, ExtWorkspaceHandleV1 as Space},
        ext_workspace_manager_v1::{self as manager, ExtWorkspaceManagerV1 as Manager},
    };
    pub use wayland_protocols_wlr::foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::{self as window, ZwlrForeignToplevelHandleV1 as Window},
        zwlr_foreign_toplevel_manager_v1::ZwlrForeignToplevelManagerV1 as WindowManager,
    };
}

use wire::{Group, Manager, Space, Window, group, manager, panel, space, window};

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
pub struct RailUpdates {
    pub layout: bool,
    pub brightness: bool,
    pub focus: bool,
}

/// Desktop snapshots published at each protocol's done boundary.
#[derive(Default)]
pub struct Desktop {
    pub launches: Launches,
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
    pub window_icons: panel_events::WindowIcons,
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
    pub layout: Option<LayoutLabel>,
    layout_switchable: bool,
    pub updates: RailUpdates,
}

impl Desktop {
    pub fn active_number(&self) -> Option<usize> {
        (0..10)
            .find(|&i| self.workspace(i) == Workspace::Active)
            .map(|i| i + 1)
    }

    /// Open windows eligible for the dock.
    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    pub fn set_manager(&mut self, manager: Manager) {
        self.manager = Some(manager);
    }

    pub fn handle_window_event(
        &mut self,
        handle: &Window,
        event: window::Event,
        has_title_readers: bool,
    ) {
        match event {
            window::Event::AppId { app_id } => {
                let seq = self.next_seq;
                let pending = self.pending_windows.entry(handle.id()).or_default();

                if pending.handle.is_none() {
                    pending.handle = Some(handle.clone());
                    pending.seq = seq;
                    self.next_seq += 1;
                }

                pending.app = Some(app_id)
            }
            window::Event::Title { title } => {
                self.pending_windows.entry(handle.id()).or_default().title = Some(title);
            }
            window::Event::State { state } => {
                let pending = self.pending_windows.entry(handle.id()).or_default();
                let flags = state.as_chunks::<4>().0;
                pending.active = flags.contains(&(window::State::Activated as u32).to_ne_bytes());
                pending.minimized =
                    flags.contains(&(window::State::Minimized as u32).to_ne_bytes());
            }
            window::Event::Done => {
                // Titles are read on demand except by open previews and app menus.
                if self.commit_window(handle.id()) && has_title_readers {
                    self.changed = true;
                }
            }
            window::Event::Closed => {
                self.pending_windows.remove(&handle.id());
                self.remove_window(&handle.id());
                handle.destroy();
            }
            _ => {}
        }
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
