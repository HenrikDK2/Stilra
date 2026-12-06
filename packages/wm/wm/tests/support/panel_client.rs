use stilra_panel_protocol::panel::wm_panel_v1::{self as panel, WmPanelV1};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::GlobalListContents,
    protocol::{wl_output::WlOutput, wl_registry::WlRegistry},
};

use wayland_protocols::ext::workspace::v1::client::{
    ext_workspace_group_handle_v1 as group, ext_workspace_handle_v1 as space,
    ext_workspace_manager_v1 as manager,
};

type Manager = manager::ExtWorkspaceManagerV1;
type Group = group::ExtWorkspaceGroupHandleV1;
type Space = space::ExtWorkspaceHandleV1;

#[derive(Default)]
struct Monitor {
    handles: Vec<Space>,
    names: Vec<String>,
    coordinates: Vec<u32>,
    flags: [u32; 10],
    received: [bool; 10],
    members: usize,
    outputs: usize,
    active: usize,
    workspace: usize,
    windows: [Vec<(String, u32)>; 10],
    modes: [u32; 10],
}

impl Dispatch<WlRegistry, GlobalListContents> for Monitor {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Monitor: ignore WlOutput);

impl Dispatch<Manager, ()> for Monitor {
    wayland_client::event_created_child!(Monitor,Manager,[0=>(Group,()),1=>(Space,())]);
    fn event(
        state: &mut Self,
        _: &Manager,
        event: manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            manager::Event::Workspace { workspace } => state.handles.push(workspace),
            manager::Event::Done => eprintln!("active {}", state.active),
            _ => {}
        }
    }
}

impl Dispatch<Group, ()> for Monitor {
    fn event(
        state: &mut Self,
        _: &Group,
        event: group::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            group::Event::WorkspaceEnter { .. } => state.members += 1,
            group::Event::OutputEnter { .. } => state.outputs += 1,
            _ => {}
        }
    }
}

impl Dispatch<Space, ()> for Monitor {
    fn event(
        state: &mut Self,
        handle: &Space,
        event: space::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            space::Event::Name { name } => state.names.push(name),
            space::Event::Coordinates { coordinates } => state
                .coordinates
                .push(u32::from_ne_bytes(coordinates.try_into().unwrap())),
            space::Event::State { state: flags } => {
                let index = state.handles.iter().position(|h| h == handle).unwrap();
                state.flags[index] = flags.into();

                if state.flags[index] & 1 != 0 {
                    state.active = index + 1;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WmPanelV1, ()> for Monitor {
    fn event(
        state: &mut Self,
        panel: &WmPanelV1,
        event: panel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            panel::Event::Workspace { workspace, mode } => {
                state.workspace = workspace as usize - 1;
                state.received[state.workspace] = true;
                state.windows[state.workspace].clear();
                state.modes[state.workspace] = mode.into();
            }
            panel::Event::Window {
                x,
                y,
                width,
                height,
                app_id,
                focused,
            } => {
                assert!(width > 0 && height > 0 && x + width <= 65535 && y + height <= 65535);

                if state.workspace == 1 && state.modes[1] == 0 {
                    assert_eq!((x, y, width, height), (0, 0, 65535, 65535));
                }

                state.windows[state.workspace].push((app_id, focused));
            }
            panel::Event::Show { origin } => eprintln!("show {}", u32::from(origin)),
            panel::Event::Done => {
                eprintln!(
                    "sketch {:?} {:?} mode {}",
                    state.windows[1], state.windows[2], state.modes[1]
                );

                if !state.windows[1].is_empty() && state.modes[1] == 1 {
                    panel.set_mode(2, panel::Mode::Tiling);
                }
            }
            _ => {}
        }
    }
}

pub fn set_mode(floating: bool) -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = crate::harness::connect::<Monitor>()?;
    let panel: WmPanelV1 = globals.bind(&queue.handle(), 1..=1, ())?;

    let mode = if floating {
        panel::Mode::Floating
    } else {
        panel::Mode::Tiling
    };
    panel.set_mode(1, mode);
    queue.roundtrip(&mut Monitor::default())?;

    Ok(())
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (_, globals, mut queue) = crate::harness::connect::<Monitor>()?;
    let q = queue.handle();
    let manager: Manager = globals.bind(&q, 1..=1, ())?;
    let _output: WlOutput = globals.bind(&q, 1..=1, ())?;
    let panel: WmPanelV1 = globals.bind(&q, 1..=1, ())?;
    let mut state = Monitor::default();
    queue.roundtrip(&mut state)?;
    assert_eq!((state.active, state.members, state.outputs), (1, 10, 1));
    assert_eq!(
        state.names,
        (1..=10).map(|i| i.to_string()).collect::<Vec<_>>()
    );
    assert_eq!(state.coordinates, (0..10).collect::<Vec<_>>());
    assert!(state.received.into_iter().all(|received| received));
    assert_eq!(state.flags, [1, 4, 4, 4, 4, 4, 4, 4, 4, 4]);
    state.handles[1].activate();
    queue.roundtrip(&mut state)?;
    assert_eq!(state.active, 1);
    manager.commit();
    panel.set_mode(2, panel::Mode::Floating);

    loop {
        queue.blocking_dispatch(&mut state)?;
    }
}
