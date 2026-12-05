//! `xdg_dialog_v1` mode of the protocols client.
//!
//! `proto-dialog`: maps a parent window and a child window that sets the
//! parent and `set_modal`, prints `dialog ready focus=<parent|child>`, then
//! runs stdin commands (`modal`, `unmodal`, `sync`, `duplicate`). Each command
//! prints `dialog applied focus=<parent|child|none>` after the compositor
//! handled it, preceded by every pointer event the client received since the
//! last command.
use super::protocols_client::{Probe, map_window};
use super::*;
use std::io::BufRead;
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::dialog::v1::client::{
    xdg_dialog_v1 as dialog, xdg_wm_dialog_v1 as manager,
};

type Queue = wayland_client::EventQueue<Probe>;

pub(super) fn map_child(
    client: &mut Client,
    queue: &QueueHandle<Client>,
    compositor: &wl_compositor::WlCompositor,
    base: &xdg_wm_base::XdgWmBase,
    parent: &xdg_toplevel::XdgToplevel,
    buffer: impl FnOnce() -> wl_buffer::WlBuffer,
) {
    let child = compositor.create_surface(queue, ());
    let xdg = base.get_xdg_surface(&child, queue, ());
    let top = xdg.get_toplevel(queue, ());
    top.set_parent(Some(parent));
    client.dialog = Some((child.clone(), buffer(), xdg));
    child.commit();
}

pub(super) fn run(
    connection: &Connection,
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    seat.get_keyboard(q, ());
    seat.get_pointer(q, ());
    probe.pointer_trace = true;

    let manager: manager::XdgWmDialogV1 = globals.bind(q, 1..=1, ())?;
    let (parent, parent_role, _parent_file) = map_window(globals, queue, probe)?;
    probe.configured = false;
    let (child, child_role, _child_file) = map_window(globals, queue, probe)?;

    child_role.set_parent(Some(&parent_role));
    let dialog = manager.get_xdg_dialog(&child_role, q, ());
    dialog.set_modal();
    queue.roundtrip(probe)?;
    report(queue, probe, "ready", &parent, &child)?;

    for command in std::io::stdin().lock().lines() {
        match command?.as_str() {
            "modal" => dialog.set_modal(),
            "unmodal" => dialog.unset_modal(),
            "sync" => {}
            "duplicate" => {
                manager.get_xdg_dialog(&child_role, q, ());
                assert!(queue.roundtrip(probe).is_err());

                let error = connection.protocol_error().ok_or("no protocol error")?;
                assert_eq!(error.code, manager::Error::AlreadyUsed as u32);
                eprintln!("dialog error");
                return Ok(());
            }
            other => return Err(format!("unknown command {other}").into()),
        }

        queue.roundtrip(probe)?;
        report(queue, probe, "applied", &parent, &child)?;
    }

    Ok(())
}

fn report(
    queue: &mut Queue,
    probe: &mut Probe,
    word: &str,
    parent: &wl_surface::WlSurface,
    child: &wl_surface::WlSurface,
) -> Result<(), Box<dyn std::error::Error>> {
    queue.roundtrip(probe)?;

    let focus = match &probe.keyboard {
        Some(surface) if surface == parent => "parent",
        Some(surface) if surface == child => "child",
        _ => "none",
    };

    eprintln!("dialog {word} focus={focus}");

    Ok(())
}

delegate_noop!(Probe: ignore manager::XdgWmDialogV1);
delegate_noop!(Probe: ignore dialog::XdgDialogV1);
