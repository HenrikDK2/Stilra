use std::collections::BTreeMap;
use stilra_journey::testing::PassHarness;
use stilra_wlclient::noop_core;
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::{
    session_lock::v1::client::{
        ext_session_lock_manager_v1::ExtSessionLockManagerV1 as LockManager,
        ext_session_lock_v1::ExtSessionLockV1 as Lock,
    },
    workspace::v1::client::{
        ext_workspace_group_handle_v1::ExtWorkspaceGroupHandleV1 as ClientGroup,
        ext_workspace_handle_v1::{self as client_space, ExtWorkspaceHandleV1 as ClientSpace},
        ext_workspace_manager_v1::{
            self as client_manager, ExtWorkspaceManagerV1 as ClientManager,
        },
    },
};
use wm::internals::config::ConfigState as _;
use wm_core::{config::Config, keymap::Mods};
use wm_state::State;

#[derive(Default)]
struct Probe {
    globals: BTreeMap<String, u32>,
    handles: Vec<ClientSpace>,
    capabilities: Vec<client_space::WorkspaceCapabilities>,
}

stilra_journey::testing::peer::record_globals!(Probe);
noop_core!(Probe: ClientGroup, LockManager, Lock);

impl Dispatch<ClientManager, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ClientManager,
        event: client_manager::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let client_manager::Event::Workspace { workspace } = event {
            state.handles.push(workspace);
        }
    }

    wayland_client::event_created_child!(Probe, ClientManager, [
        client_manager::EVT_WORKSPACE_GROUP_OPCODE => (ClientGroup, ()),
        client_manager::EVT_WORKSPACE_OPCODE => (ClientSpace, ()),
    ]);
}

impl Dispatch<ClientSpace, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &ClientSpace,
        event: client_space::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let client_space::Event::Capabilities {
            capabilities: wayland_client::WEnum::Value(caps),
        } = event
        {
            state.capabilities.push(caps);
        }
    }
}

#[stilra_unit::test]
fn untrusted_client_and_locked_panel_cannot_switch_workspace() {
    let (harness, stream) = PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let mut client = stilra_journey::testing::peer::Peer::<Probe>::new(stream);
    let mut pump = |c: &mut stilra_journey::testing::peer::Peer<Probe>, s: &mut State| {
        c.dispatch();
        display.dispatch_clients(s).unwrap();
        display.flush_clients().unwrap();
        c.dispatch();
    };
    pump(&mut client, &mut state);

    // 1) Untrusted client sees no Activate capability and cannot switch workspaces.
    let mgr: ClientManager = client.bind_default();
    pump(&mut client, &mut state);
    assert_eq!(client.probe.handles.len(), 10);
    assert!(
        client
            .probe
            .capabilities
            .iter()
            .all(|caps| !caps.contains(client_space::WorkspaceCapabilities::Activate)),
        "untrusted client must not receive Activate capability"
    );

    client.probe.handles[2].activate();
    mgr.commit();
    pump(&mut client, &mut state);
    assert_eq!(
        state.model.active_workspace(),
        0,
        "untrusted client must not switch workspace"
    );

    // 2) Trusted panel receives Activate capability and can switch while unlocked.
    let path = std::env::current_exe().unwrap();
    let config = Config::parse(
        &format!("app {} {{\n panel-control = allow\n}}\n", path.display()),
        Mods::SUPER,
    )
    .unwrap();
    state.apply_apps(config.apps, Default::default());

    client.probe.handles.clear();
    client.probe.capabilities.clear();
    let trusted_mgr: ClientManager = client.bind_default();
    pump(&mut client, &mut state);
    assert!(
        client
            .probe
            .capabilities
            .iter()
            .all(|caps| caps.contains(client_space::WorkspaceCapabilities::Activate)),
        "trusted panel must receive Activate capability"
    );

    client.probe.handles[2].activate();
    trusted_mgr.commit();
    pump(&mut client, &mut state);
    assert_eq!(state.model.active_workspace(), 2);

    // 3) Even a trusted panel cannot switch workspaces while locked — including
    //    an Activate queued before lock and committed while locked.
    client.probe.handles[3].activate();
    pump(&mut client, &mut state);
    let _lock = client
        .bind_default::<LockManager>()
        .lock(&client.queue.handle(), ());
    pump(&mut client, &mut state);
    assert!(state.session.lock.locked());

    trusted_mgr.commit();
    pump(&mut client, &mut state);
    assert_eq!(
        state.model.active_workspace(),
        2,
        "workspace activation must be ignored while locked"
    );
}
