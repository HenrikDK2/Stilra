//! Wire events and nonblocking transport for the two-client DND fixture.
use std::collections::BTreeMap;
use stilra_journey::testing::peer::record_globals;
use stilra_wlclient::noop_core;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{
        wl_compositor::WlCompositor, wl_data_device, wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::WlDataOffer, wl_data_source, wl_pointer, wl_seat::WlSeat,
        wl_surface::WlSurface,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceEvent {
    Dropped,
    Finished,
    Cancelled,
}

#[derive(Default)]
pub(super) struct Probe {
    globals: BTreeMap<String, u32>,
    pub press_serial: u32,
    pub enter_serial: u32,
    pub offer: Option<WlDataOffer>,
    pub drops: usize,
    pub events: Vec<SourceEvent>,
    pub surface: Option<WlSurface>,
    pub device: Option<wl_data_device::WlDataDevice>,
    pub source: Option<wl_data_source::WlDataSource>,
}

noop_core!(Probe: WlCompositor, WlSurface, WlSeat, WlDataDeviceManager, WlDataOffer);

record_globals!(Probe);

impl Dispatch<wl_pointer::WlPointer, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial,
            state: WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } = event
        {
            state.press_serial = serial;
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Enter { serial, id, .. } => {
                state.enter_serial = serial;
                state.offer = id;
            }
            wl_data_device::Event::Drop => state.drops += 1,
            _ => {}
        }
    }

    wayland_client::event_created_child!(Probe, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ())
    ]);
}

impl Dispatch<wl_data_source::WlDataSource, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_source::Event::DndDropPerformed => state.events.push(SourceEvent::Dropped),
            wl_data_source::Event::DndFinished => state.events.push(SourceEvent::Finished),
            wl_data_source::Event::Cancelled => state.events.push(SourceEvent::Cancelled),
            _ => {}
        }
    }
}

pub(super) type Peer = stilra_journey::testing::peer::Peer<Probe>;
