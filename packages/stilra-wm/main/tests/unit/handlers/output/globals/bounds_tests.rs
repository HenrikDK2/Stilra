//! H31: per-client cap and disconnect cleanup for `zxdg_output_v1` and `wl_output`.

use stilra_wlclient::noop_core;
use wayland_client::protocol::*;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1 as client_manager, zxdg_output_v1 as client_xdg_output,
};
use wm_dispatch_base::output_globals::MAX_OUTPUTS_PER_CLIENT;
use wm_lifecycle::cleanup::LifecycleCleanupState as _;

#[derive(Default)]
struct Client {
    output_global: Option<u32>,
    output: Option<wl_output::WlOutput>,
    xdg_manager: Option<client_manager::ZxdgOutputManagerV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Client {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_output" if state.output.is_none() => {
                    state.output_global = Some(name);
                    state.output = Some(registry.bind(name, 4, queue, ()));
                }
                "zxdg_output_manager_v1" => {
                    state.xdg_manager = Some(registry.bind(name, 3, queue, ()))
                }
                _ => {}
            }
        }
    }
}

noop_core!(Client: wl_output::WlOutput);
delegate_noop!(Client: ignore client_manager::ZxdgOutputManagerV1);
delegate_noop!(Client: ignore client_xdg_output::ZxdgOutputV1);

#[stilra_unit::test]
fn xdg_output_enforces_cap_and_prunes_on_disconnect() {
    let (harness, socket) = stilra_journey::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let connection = Connection::from_socket(socket).unwrap();
    let mut queue = connection.new_event_queue::<Client>();
    let handle = queue.handle();
    let mut client = Client::default();

    connection.display().get_registry(&handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    queue.blocking_dispatch(&mut client).unwrap();

    let output = client.output.as_ref().unwrap().clone();
    let manager = client.xdg_manager.as_ref().unwrap().clone();
    let mut objs = Vec::new();
    for _ in 0..MAX_OUTPUTS_PER_CLIENT {
        objs.push(manager.get_xdg_output(&output, &handle, ()));
    }

    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).unwrap();
    assert_eq!(state.displays.xdg.len(), MAX_OUTPUTS_PER_CLIENT);

    // Cap + 1 must be rejected.
    let _extra = manager.get_xdg_output(&output, &handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    assert!(
        stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).is_err(),
        "cap + 1 xdg_output must disconnect client"
    );

    // Disconnect must prune xdg_outputs immediately on dispatch without announce_scale.
    drop((objs, client, queue, connection));
    display.dispatch_clients(&mut state).unwrap();
    assert!(state.displays.xdg.is_empty());
}

#[stilra_unit::test]
fn wl_output_enforces_cap_and_prunes_on_disconnect() {
    let (harness, socket) = stilra_journey::testing::PassHarness::new(false);
    let (mut display, mut state) = harness.into_parts();
    let connection = Connection::from_socket(socket).unwrap();
    let mut queue = connection.new_event_queue::<Client>();
    let handle = queue.handle();
    let mut client = Client::default();

    let registry = connection.display().get_registry(&handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    queue.blocking_dispatch(&mut client).unwrap();

    let global = client.output_global.expect("wl_output global");
    let mut outputs = Vec::new();
    // Client already bound 1 wl_output during registry discovery.
    for _ in 1..MAX_OUTPUTS_PER_CLIENT {
        outputs.push(registry.bind::<wl_output::WlOutput, _, _>(global, 4, &handle, ()));
    }

    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).unwrap();
    assert_eq!(state.displays.wl.len(), MAX_OUTPUTS_PER_CLIENT);

    // Cap + 1 bind must post a protocol error without growing wl_outputs.
    let _extra = registry.bind::<wl_output::WlOutput, _, _>(global, 4, &handle, ());
    connection.flush().unwrap();
    display.dispatch_clients(&mut state).unwrap();
    display.flush_clients().unwrap();
    assert_eq!(state.displays.wl.len(), MAX_OUTPUTS_PER_CLIENT);
    assert!(
        stilra_journey::testing::wayland::dispatch_available(&mut queue, &mut client).is_err(),
        "cap + 1 wl_output bind must disconnect client"
    );

    // Disconnect must prune tracked wl_outputs on dispatch_clients.
    drop((outputs, registry, client, queue, connection));
    state.dispatch_clients(&mut display).unwrap();
    assert!(state.displays.wl.is_empty());
}
