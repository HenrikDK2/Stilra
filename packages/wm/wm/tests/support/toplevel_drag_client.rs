use super::{
    protocols_client::{Probe, map_window},
    *,
};

use wayland_protocols::xdg::toplevel_drag::v1::client::{
    xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1, xdg_toplevel_drag_v1::XdgToplevelDragV1,
};

delegate_noop!(Probe: ignore XdgToplevelDragManagerV1);
delegate_noop!(Probe: ignore XdgToplevelDragV1);
delegate_noop!(Probe: ignore wl_data_device_manager::WlDataDeviceManager);
delegate_noop!(Probe: ignore wl_data_offer::WlDataOffer);

impl Dispatch<wl_touch::WlTouch, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_touch::Event::Down { serial, .. } = event {
            probe.dnd.pressed = Some(serial);
        }
    }
}

#[derive(Default)]
pub(super) struct Events {
    pub(super) pressed: Option<u32>,
    dock: bool,
    finished: bool,
    offer: Option<wl_data_offer::WlDataOffer>,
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
            wl_data_device::Event::Enter { id, .. } => {
                if state.dnd.dock {
                    use wl_data_device_manager::DndAction;

                    let offer = id.as_ref().expect("drag offer");
                    offer.accept(0, Some("application/x-tab".into()));
                    offer.set_actions(DndAction::Move, DndAction::Move);
                }

                state.dnd.offer = id;
                eprintln!("drag enter");
            }
            wl_data_device::Event::Drop => {
                let offer = state.dnd.offer.take().expect("drop offer");
                offer.finish();
                offer.destroy();
                eprintln!("drag docked");
            }
            wl_data_device::Event::Motion { .. } => eprintln!("drag motion"),
            _ => {}
        }
    }

    wayland_client::event_created_child!(Probe, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ())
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
            wl_data_source::Event::DndFinished => state.dnd.finished = true,
            wl_data_source::Event::Cancelled => panic!("drag cancelled"),
            _ => {}
        }
    }
}

pub(super) fn run(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Probe>,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    let (origin, _top, _buffer) = map_window(globals, queue, probe)?;
    let mode = std::env::args().nth(2);
    probe.dnd.dock = mode.as_deref() == Some("dock");
    let q = queue.handle();
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&q, 1..=5, ())?;
    let _pointer = seat.get_pointer(&q, ());
    let _keyboard = (mode.as_deref() == Some("keyboard")).then(|| seat.get_keyboard(&q, ()));
    let _touch = (mode.as_deref() == Some("touch")).then(|| seat.get_touch(&q, ()));
    let data = globals.bind::<wl_data_device_manager::WlDataDeviceManager, _, _>(&q, 3..=3, ())?;
    let device = data.get_data_device(&seat, &q, ());
    let source = data.create_data_source(&q, ());
    source.offer("application/x-tab".into());
    source.set_actions(wl_data_device_manager::DndAction::Move);
    let manager = globals.bind::<XdgToplevelDragManagerV1, _, _>(&q, 1..=1, ())?;
    let drag = manager.get_xdg_toplevel_drag(&source, &q, ());
    queue.roundtrip(probe)?;
    eprintln!("drag ready");

    while probe.dnd.pressed.is_none() {
        queue.blocking_dispatch(probe)?;
    }

    let compositor = globals.bind::<wl_compositor::WlCompositor, _, _>(&q, 5..=6, ())?;
    let icon = compositor.create_surface(&q, ());
    let (icon_buffer, _icon_file) =
        harness::solid_buffer(globals, &q, 20, 20, wl_shm::Format::Xrgb8888, 0x00e0_e0e0)?;
    device.start_drag(
        Some(&source),
        &origin,
        Some(&icon),
        probe.dnd.pressed.unwrap(),
    );
    icon.attach(Some(&icon_buffer), 0, 0);
    icon.offset(2, 0);
    icon.damage(0, 0, 20, 20);
    icon.commit();
    let base = globals.bind::<xdg_wm_base::XdgWmBase, _, _>(&q, 1..=1, ())?;
    let surface = compositor.create_surface(&q, ());
    let xdg = base.get_xdg_surface(&surface, &q, ());
    let top = xdg.get_toplevel(&q, ());
    drag.attach(&top, 8, 8);
    probe.configured = false;
    surface.commit();

    while !probe.configured {
        queue.blocking_dispatch(probe)?;
    }

    let (buffer, _file) =
        harness::solid_buffer(globals, &q, 64, 64, wl_shm::Format::Xrgb8888, 0x0090_9090)?;
    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, 64, 64);
    surface.commit();
    queue.roundtrip(probe)?;
    eprintln!("drag mapped");

    while !probe.dnd.finished {
        queue.blocking_dispatch(probe)?;
    }

    drag.destroy();
    queue.roundtrip(probe)?;
    eprintln!("drag dropped");
    let _ = std::io::stdin().read_line(&mut String::new())?;
    Ok(())
}
