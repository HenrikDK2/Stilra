//! The `popup` mode of the flow client: a grabbing 8x8 popup below the
//! window (or layer surface), kept until dismissed, then destroyed.
use super::*;

impl Dispatch<wl_touch::WlTouch, ()> for Client {
    fn event(
        client: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_touch::Event::Down { serial, .. } => client.serial = serial,
            wl_touch::Event::Up { .. } if client.popup.is_none() => client.done = true,
            _ => {}
        }
    }
}

/// The window's surfaces and globals a popup is built from.
pub(super) struct Parent<'a> {
    pub(super) globals: &'a wayland_client::globals::GlobalList,
    pub(super) compositor: &'a wl_compositor::WlCompositor,
    pub(super) shm: &'a wl_shm::WlShm,
    pub(super) seat: &'a wl_seat::WlSeat,
    pub(super) xdg: Option<&'a xdg_surface::XdgSurface>,
    pub(super) layer: Option<layer::ZwlrLayerSurfaceV1>,
}

pub(super) fn exercise(
    parent: Parent<'_>,
    queue: &mut wayland_client::EventQueue<Client>,
    client: &mut Client,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let base = parent
        .globals
        .bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
    let pos = base.create_positioner(q, ());
    pos.set_size(8, 8);
    pos.set_anchor_rect(10, 10, 2, 2);
    pos.set_anchor(xdg_positioner::Anchor::BottomRight);
    pos.set_gravity(xdg_positioner::Gravity::BottomRight);
    let child = parent.compositor.create_surface(q, ());
    let xdg = base.get_xdg_surface(&child, q, ());
    let popup = xdg.get_popup(parent.xdg, &pos, q, ());

    if let Some(layer) = parent.layer {
        layer.get_popup(&popup);
    }

    popup.grab(parent.seat, client.serial);
    let mut tile = harness::shm_file(256)?;
    tile.write_all(&[200; 256])?;
    let pool = parent.shm.create_pool(tile.as_fd(), 256, q, ());
    let buf = pool.create_buffer(0, 8, 8, 32, wl_shm::Format::Xrgb8888, q, ());
    child.commit();
    client.popup = Some((xdg, child, buf));
    client.done = false;

    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    popup.destroy();
    client.done = false;

    while !client.done {
        queue.blocking_dispatch(client)?;
    }

    Ok(())
}
