use super::*;
use std::{
    os::fd::AsFd,
    sync::{Mutex, MutexGuard},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child,
    protocol::{wl_data_device, wl_data_offer, wl_data_source},
};

pub(super) struct Device;
pub(super) struct Source;

#[derive(Default)]
pub(super) struct Offer {
    uri: bool,
    tile: bool,
    copy: bool,
}

fn data(offer: &WlDataOffer) -> MutexGuard<'_, Offer> {
    let data = offer.data::<Mutex<Offer>>();
    data.expect("every offer is created with one")
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn copy(offer: &WlDataOffer) -> bool {
    data(offer).copy
}

impl Dispatch<WlDataOffer, Mutex<Offer>> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &Mutex<Offer>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut offer = data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        match event {
            wl_data_offer::Event::Offer { mime_type } => match mime_type.as_str() {
                URI_LIST => offer.uri = true,
                DOCK_TILE => offer.tile = true,
                _ => {}
            },
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } => offer.copy = action == DndAction::Copy,
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, Device> for State {
    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Mutex::<Offer>::default())
    ]);

    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &Device,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Selection { id: Some(offer) } => offer.destroy(),
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: Some(offer),
            } => {
                state.leave_dock_drop();
                let output = state
                    .screens
                    .iter()
                    .find(|(_, screen)| screen.surface.as_ref() == Some(&surface))
                    .map(|(output, _)| output);

                if let Some(output) = output
                    && let Some(drop) = &mut state.dock_drop
                    && !drop.installing
                    && drop.ready.is_none()
                {
                    drop.enter(offer, serial, output, (x as i32, y as i32));
                } else {
                    offer.destroy();
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(hover) = state
                    .dock_drop
                    .as_mut()
                    .and_then(|drop| drop.hover.as_mut())
                {
                    hover.at = (x as i32, y as i32);
                }
            }
            wl_data_device::Event::Leave => state.leave_dock_drop(),
            wl_data_device::Event::Drop => state.finish_dock_drop(),
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, Source> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &Source,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(
            event,
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished
        ) {
            source.destroy();

            if let Some(drop) = &mut state.dock_drop
                && drop
                    .source
                    .as_ref()
                    .is_some_and(|(active, _)| active == source)
            {
                drop.source = None;
            }
        }
    }
}

impl DockDrop {
    fn enter(&mut self, offer: WlDataOffer, serial: u32, output: u32, at: (i32, i32)) {
        let (tile, uri) = {
            let data = data(&offer);
            (data.tile, data.uri)
        };

        let item = self
            .source
            .as_ref()
            .filter(|_| tile)
            .map(|(_, key)| Item::Tile(key.clone()));
        offer.set_actions(DndAction::Copy, DndAction::Copy);
        offer.accept(serial, None);

        if uri
            && item.is_none()
            && let Ok(fd) = self.transfers.receive(serial)
        {
            offer.receive(URI_LIST.into(), fd.as_fd());
        }

        self.hover = Some(Hover {
            offer,
            serial,
            output,
            at,
            item,
            slot: None,
            accepted: false,
        });
    }
}

impl State {
    fn leave_dock_drop(&mut self) {
        if let Some(hover) = self.dock_drop.as_mut().and_then(|drop| drop.hover.take()) {
            hover.offer.destroy();

            if let Some(screen) = self.screens.get_mut(hover.output) {
                screen.close_dock_gap(monotonic_ns());
            }
        }
    }

    pub(super) fn sync_dock_target(&mut self, monotonic_now_ns: u64) {
        if let Some(drop) = &mut self.dock_drop
            && let Some(hover) = &mut drop.hover
        {
            let screen = self.screens.get_mut(hover.output);
            let target = hover
                .item
                .as_ref()
                .zip(screen.as_ref())
                .and_then(|(item, screen)| screen.dock_slot(hover.at, item.key()));
            hover.slot = target.map(|(slot, _)| slot).filter(|_| {
                drop.motion.is_some()
                    && !drop.installing
                    && drop.ready.is_none()
                    && copy(&hover.offer)
            });
            let accepted = hover.slot.is_some();

            if accepted != hover.accepted {
                hover.accepted = accepted;
                let item = hover.item.as_ref().filter(|_| accepted);
                hover
                    .offer
                    .accept(hover.serial, item.map(|item| item.mime().into()));
            }

            if let Some(screen) = screen {
                if let Some(motion) = drop.motion
                    && let Some(slot) = hover.slot
                    && let Some((_, source)) = target
                    && let Some(item) = &hover.item
                {
                    screen.open_dock_gap(slot, source, item, monotonic_now_ns, motion);
                } else {
                    screen.close_dock_gap(monotonic_now_ns);
                }
            }
        }
    }

    fn finish_dock_drop(&mut self) {
        // Motion and Drop may arrive in the same dispatch, before idle paints the gap.
        let now = monotonic_ns();
        self.sync_dock_target(now);
        let Some(drop) = &mut self.dock_drop else {
            return;
        };

        let Some(hover) = drop.hover.take() else {
            return;
        };

        if hover.accepted {
            hover.offer.finish();
        }
        hover.offer.destroy();
        let Some(screen) = self.screens.get_mut(hover.output) else {
            return;
        };

        if let (Some(slot), Some(item), Some(rail)) = (hover.slot, hover.item, &screen.rail) {
            let before = rail
                .plan
                .apps
                .iter()
                .filter(|app| app.bookmarked && app.key != item.key())
                .nth(slot)
                .map(|app| app.key.clone());
            let placement = Placement {
                output: hover.output,
                before,
            };

            match item {
                Item::Tile(key) => drop.ready = Some((placement, key)),
                Item::File(app, _) => drop.install(Job::Install(placement, app)),
            }

            if drop.installing || drop.ready.is_some() {
                screen.settle_dock_gap(now);
                return;
            }
        }

        screen.close_dock_gap(monotonic_ns());
    }
}

impl DockDrop {
    pub(crate) fn attach(
        &mut self,
        seat: &wayland_client::protocol::wl_seat::WlSeat,
        queue: &QueueHandle<State>,
    ) {
        self.device = Some(self.manager.get_data_device(seat, queue, Device));
    }
}
impl State {
    pub(crate) fn detach_dock_device(&mut self) {
        self.leave_dock_drop();
        if let Some(drop) = &mut self.dock_drop {
            drop.press = None;
            if let Some((source, _)) = drop.source.take() {
                source.destroy();
            }
            if let Some(device) = drop.device.take() {
                device.release();
            }
        }
    }
}
