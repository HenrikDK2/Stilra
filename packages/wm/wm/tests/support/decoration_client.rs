//! `zxdg_decoration_manager_v1` mode of the protocols client.
//!
//! `proto-decoration`: maps a window and binds a decoration; prints
//! `decoration server_side` for the first configure, asks for `client_side`
//! (prints `decoration server_side` again), unsets the mode (same), then a
//! second decoration object for the toplevel is a protocol error.
use super::protocols_client::{Probe, map_window};
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1 as manager, zxdg_toplevel_decoration_v1 as decoration,
};

type Queue = wayland_client::EventQueue<Probe>;

pub(super) fn run(
    connection: &Connection,
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let manager: manager::ZxdgDecorationManagerV1 = globals.bind(q, 1..=1, ())?;
    let (_surface, toplevel, _file) = map_window(globals, queue, probe)?;
    let object = manager.get_toplevel_decoration(&toplevel, q, ());
    queue.roundtrip(probe)?;

    object.set_mode(decoration::Mode::ClientSide);
    queue.roundtrip(probe)?;

    object.unset_mode();
    queue.roundtrip(probe)?;

    // Destroying the object lets the toplevel have a new one.
    object.destroy();
    let second = manager.get_toplevel_decoration(&toplevel, q, ());
    queue.roundtrip(probe)?;

    let _third = manager.get_toplevel_decoration(&toplevel, q, ());
    assert!(queue.roundtrip(probe).is_err());

    let error = connection.protocol_error().ok_or("no protocol error")?;
    assert_eq!(error.code, decoration::Error::AlreadyConstructed as u32);
    drop(second);
    eprintln!("decoration error");

    Ok(())
}

impl Dispatch<decoration::ZxdgToplevelDecorationV1, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &decoration::ZxdgToplevelDecorationV1,
        event: decoration::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let decoration::Event::Configure { mode } = event {
            eprintln!("decoration {mode:?}");
        }
    }
}

delegate_noop!(Probe: ignore manager::ZxdgDecorationManagerV1);
