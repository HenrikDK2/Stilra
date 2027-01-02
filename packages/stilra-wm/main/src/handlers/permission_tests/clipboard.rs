use super::*;
use crate::handlers::selection::data_control::{announce_controls, control_select};
use crate::handlers::selection::data_device::upkeep::DataDeviceState as _;
use crate::input::focus::FocusStateApi as _;
use std::os::{fd::AsFd, unix::net::UnixStream};
use stilra_wlclient::noop_core;
use wayland_client::protocol::{
    wl_compositor::WlCompositor,
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::WlDataDeviceManager,
    wl_data_offer::WlDataOffer,
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self as ext, ExtDataControlDeviceV1 as ExtDevice},
    ext_data_control_manager_v1::ExtDataControlManagerV1 as ExtManager,
    ext_data_control_offer_v1::ExtDataControlOfferV1 as ExtOffer,
    ext_data_control_source_v1::ExtDataControlSourceV1 as ExtSource,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self as wlr, ZwlrDataControlDeviceV1 as WlrDevice},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1 as WlrManager,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1 as WlrOffer,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1 as WlrSource,
};

#[derive(Default)]
pub(super) struct Selections {
    clipboard: usize,
    primary: usize,
    ext: Option<ExtOffer>,
    wlr: Option<WlrOffer>,
    focused: Option<WlDataOffer>,
}

noop_core!(Probe: WlDataDeviceManager, WlDataOffer);

impl Dispatch<WlDataDevice, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = event {
            state.selections.focused = id;
        }
    }
    wayland_client::event_created_child!(Probe, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

#[stilra_unit::test]
fn ordinary_client_keeps_focused_paste_without_data_control() {
    let mut seat = TestSeat::new("");
    let q = &seat.queue.handle();
    let _surface = seat.bind::<WlCompositor>().create_surface(q, ());
    let _device = seat
        .bind::<WlDataDeviceManager>()
        .get_data_device(&seat.bind::<WlSeat>(), q, ());
    seat.pump();
    seat.state
        .selection
        .clipboard
        .set_x_text(Some(b"fixture".as_slice().into()));
    let id = seat.state.surfaces[0].id;
    seat.state.change_focus(Some(id));
    seat.pump();
    let offer = seat.probe.selections.focused.as_ref().unwrap();
    let (writer, _reader) = UnixStream::pair().unwrap();
    offer.receive("text/plain".into(), writer.as_fd());
    seat.pump();
    assert_eq!(
        seat.state.selection.clipboard.writes[0].1.as_ref(),
        b"fixture"
    );
}

macro_rules! check_control {
    ($protocol:ident, $manager:ident, $device:ident, $offer:ident, $source:ident, $version:literal, $test:ident) => {
        noop_core!(Probe: $manager, $offer, $source);
        impl Dispatch<$device, ()> for Probe {
            fn event(state:&mut Self, _: &$device, event: $protocol::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                match event {
                    $protocol::Event::Selection { id } => {
                        state.selections.clipboard += 1;
                        state.selections.$protocol = id;
                    }
                    $protocol::Event::PrimarySelection { .. } => state.selections.primary += 1,
                    _ => {}
                }
            }
            wayland_client::event_created_child!(Probe, $device, [
                $protocol::EVT_DATA_OFFER_OPCODE => ($offer, ()),
            ]);
        }

        #[stilra_unit::test]
        fn $test() {
            let ordinary = TestSeat::new("");
            assert!(!ordinary.probe.globals.contains_key($manager::interface().name));
            let mut seat = TestSeat::new("clipboard-control");
            let q = &seat.queue.handle();
            let name = seat.probe.globals[$manager::interface().name];
            let manager: $manager = seat.registry.bind(name, $version, q, ());
            let device = manager.get_data_device(&seat.bind::<WlSeat>(), q, ());
            let clipboard = manager.create_data_source(q, ());
            let primary = manager.create_data_source(q, ());
            clipboard.offer("text/plain".into());
            primary.offer("text/plain".into());
            device.set_selection(Some(&clipboard));
            device.set_primary_selection(Some(&primary));
            seat.pump();
            assert_eq!(seat.probe.selections.clipboard, 2);
            assert_eq!(seat.probe.selections.primary, 2);
            control_select(&mut seat.state, None);
            seat.state.selection.clipboard.set_x_text(Some(b"fixture".as_slice().into()));
            announce_controls(&mut seat.state, );
            seat.pump();
            let offer = seat.probe.selections.$protocol.clone().unwrap();
            let announcements = seat.probe.selections.clipboard;
            seat.configure("");
            announce_controls(&mut seat.state, );
            device.set_selection(None);
            device.set_primary_selection(None);
            let (writer, _reader) = UnixStream::pair().unwrap();
            offer.receive("text/plain".into(), writer.as_fd());
            seat.pump();
            assert_eq!(seat.probe.selections.clipboard, announcements);
            assert_eq!(seat.probe.selections.primary, 2);
            assert!(seat.state.selection.clipboard.x_text().is_some());
            assert!(seat.state.selection.clipboard.writes.is_empty());
        }
    }
}

check_control!(
    ext,
    ExtManager,
    ExtDevice,
    ExtOffer,
    ExtSource,
    1,
    ext_control_requires_approval
);
check_control!(
    wlr,
    WlrManager,
    WlrDevice,
    WlrOffer,
    WlrSource,
    2,
    wlr_control_requires_approval
);

#[stilra_unit::test]
fn managed_png_writer_does_not_subscribe_clear_or_publish_text() {
    use crate::capture::policy::Origin;
    let mut seat = TestSeat::new("");
    let (server, client) = UnixStream::pair().unwrap();
    let mut origin = Origin::new(&server, &seat.state.consent.policy);
    origin.identify_png_writer();
    seat.display
        .handle()
        .insert_client(server, std::sync::Arc::new(origin))
        .unwrap();
    seat.client = Connection::from_socket(client).unwrap();
    seat.queue = seat.client.new_event_queue();
    let q = &seat.queue.handle();
    seat.registry = seat.client.display().get_registry(q, ());
    seat.pump();

    seat.state.set_x_text(Some(b"fixture".as_slice().into()));
    let manager = seat.bind::<ExtManager>();
    let device = manager.get_data_device(&seat.bind::<WlSeat>(), q, ());
    let text = manager.create_data_source(q, ());
    text.offer("text/plain".into());
    device.set_selection(Some(&text));
    device.set_selection(None);
    seat.pump();
    assert!(seat.state.selection.clipboard.x_text().is_some());
    let png = manager.create_data_source(q, ());
    png.offer("image/png".into());
    device.set_selection(Some(&png));
    seat.pump();
    assert!(seat.state.selection.clipboard.x_text().is_none());
    seat.state
        .set_x_text(Some(b"replacement".as_slice().into()));
    seat.pump();
    assert_eq!(seat.probe.selections.clipboard, 0);
    assert_eq!(seat.probe.selections.primary, 0);
}
