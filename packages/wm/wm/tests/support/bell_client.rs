//! `xdg_system_bell_v1` modes.
//!
//! `proto-bell`: maps a window and rings the bell for its surface, for no
//! surface, then for its surface again; prints `bell rung`.
//! `proto-bell-output`: rings the bell with no surface or windows.
//! `bell-hook`: the config's `bell` command in the flow; prints `bell hook` and exits.
use super::protocols_client::{Probe, map_window};
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::system_bell::v1::client::xdg_system_bell_v1 as bell;

type Queue = wayland_client::EventQueue<Probe>;

pub(super) fn run(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
    with_window: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let bell: bell::XdgSystemBellV1 = globals.bind(q, 1..=1, ())?;

    if with_window {
        let (surface, _role, _file) = map_window(globals, queue, probe)?;
        bell.ring(Some(&surface));
        bell.ring(None);
        bell.ring(Some(&surface));
        queue.roundtrip(probe)?;
    } else {
        bell.ring(None);
        queue.roundtrip(probe)?;
    }

    eprintln!("bell rung");

    Ok(())
}

pub(super) fn hook() -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("bell hook");

    Ok(())
}

delegate_noop!(Probe: ignore bell::XdgSystemBellV1);
