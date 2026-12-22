use super::*;
use wayland_client::protocol::{
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::WlDataDeviceManager,
};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};

delegate_noop!(Probe: ignore WlDataDeviceManager);

impl Dispatch<WlDataDevice, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter { .. } => state.drag_enters += 1,
            wl_data_device::Event::Drop => state.drag_drops += 1,
            wl_data_device::Event::Leave => state.drag_leaves += 1,
            _ => {}
        }
    }
}

#[stilra_unit::test]
fn reset_cancels_a_valid_drag_target_before_releasing_its_button() {
    let mut fixture = Fixture::new();
    let peer = fixture.peer(0);
    let device = peer.bind_default::<WlDataDeviceManager>().get_data_device(
        &peer.bind_default::<WlSeat>(),
        &peer.queue.handle(),
        (),
    );
    fixture.pump();
    fixture.button(LEFT, true);
    let peer = fixture.peer(0);
    device.start_drag(
        None,
        peer.probe.surface.as_ref().unwrap(),
        None,
        peer.probe.pointer_serial,
    );
    fixture.pump();
    assert!(fixture.harness.state.selection.drag_drop.is_some());
    assert_eq!(fixture.peer(0).probe.drag_enters, 1);
    fixture.harness.state.reset_input();
    fixture.pump();
    assert!(fixture.harness.state.selection.drag_drop.is_none());
    assert_eq!(fixture.peer(0).probe.drag_drops, 0);
    assert_eq!(fixture.peer(0).probe.drag_leaves, 1);
    fixture.button(LEFT, false);
    assert_eq!(fixture.peer(0).probe.drag_drops, 0);
}
