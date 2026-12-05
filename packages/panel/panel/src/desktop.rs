mod actions;
pub use actions::WindowInfo;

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
    spaces: HashMap<ObjectId, SpaceSlot>,
    manager: Option<Manager>,
    seat: Option<wayland_client::protocol::wl_seat::WlSeat>,
    next_seq: u64,
    committed: [Option<Workspace>; 10],
    pending_windows: HashMap<ObjectId, Toplevel>,
    windows: HashMap<ObjectId, Toplevel>,
    pending_modes: [bool; 10],
    pub modes: [bool; 10],
    pending_workspace: usize,
    pending_sketch: [Vec<stilra_ui::Rect>; 10],
    pub sketch: [Vec<stilra_ui::Rect>; 10],
    changed_sketch: [bool; 10],
    pub changed: bool,
}

impl Workspaces for Desktop {
    fn workspace(&self, index: usize) -> Workspace {
        self.committed[index].unwrap_or(Workspace::Empty)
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
                desktop
                    .pending_windows
                    .entry(handle.id())
                    .or_default()
                    .active = state
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|bytes| *bytes == (window::State::Activated as u32).to_ne_bytes())
            }
            window::Event::Done => {
                let pending = desktop.pending_windows.entry(handle.id()).or_default();
                let committed = desktop.windows.entry(handle.id()).or_default();
                committed.app.clone_from(&pending.app);
                committed.title.clone_from(&pending.title);
                committed.active = pending.active;
                committed.handle.clone_from(&pending.handle);
                committed.seq = pending.seq;
                desktop.changed = true;
            }
            window::Event::Closed => {
                desktop.pending_windows.remove(&handle.id());
                desktop.windows.remove(&handle.id());
                desktop.changed = true;
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WmPanelV1, ()> for State {
    fn event(
        state: &mut Self,
        object: &WmPanelV1,
        event: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            panel::Event::Show {
                origin: wayland_client::WEnum::Value(origin),
            } => {
                let output = state
                    .seat
                    .keyboard_focus()
                    .or(state.seat.pointer_focus())
                    .map(|key| key.output)
                    .or_else(|| state.screens.keys().next().copied());
                if let Some(screen) = output.and_then(|id| state.screens.get_mut(&id)) {
                    screen.show(origin);
                }
            }
            panel::Event::Workspace { workspace, mode } if (1..=10).contains(&workspace) => {
                let index = workspace as usize - 1;
                state.desktop.pending_workspace = index;
                state.desktop.pending_sketch[index].clear();
                state.desktop.changed_sketch[index] = true;
                state.desktop.pending_modes[workspace as usize - 1] =
                    mode == wayland_client::WEnum::Value(panel::Mode::Floating)
            }
            panel::Event::Window {
                x,
                y,
                width,
                height,
                ..
            } => {
                state.desktop.pending_sketch[state.desktop.pending_workspace].push(
                    stilra_ui::Rect::new(x as i32, y as i32, width as i32, height as i32),
                );
            }
            panel::Event::Done => {
                let desktop = &mut state.desktop;

                for (i, changed) in desktop.changed_sketch.iter_mut().enumerate() {
                    if !std::mem::take(changed) {
                        continue;
                    }

                    std::mem::swap(&mut desktop.pending_sketch[i], &mut desktop.sketch[i]);

                    for screen in state.screens.values_mut() {
                        if let Some(popup) = &mut screen.popup
                            && popup.detail == crate::popup::Detail::Workspace(i + 1)
                        {
                            popup.dirty = true;
                        }
                    }
                }

                state.desktop.modes = state.desktop.pending_modes;
                state.desktop.changed = true;
            }
            event => state.live.handle(object, event),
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
            registry.bind::<WmPanelV1, _, _>(name, version.min(2), queue, ());
        }
        _ => {}
    }
}
