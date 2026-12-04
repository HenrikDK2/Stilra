//! `policy-list`: the ext foreign toplevel list.
use super::*;
use std::io::BufRead;
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1 as handle, ext_foreign_toplevel_list_v1 as list,
};

#[derive(Default)]
struct List {
    listed: usize,
}

pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<List>(&connection)?;
    let mut state = List::default();

    let advertised = globals.contents().with_list(|globals| {
        globals
            .iter()
            .any(|global| global.interface == "ext_foreign_toplevel_list_v1")
    });

    if !advertised {
        eprintln!("list absent");
        return Ok(());
    }

    let handle = &queue.handle();
    globals.bind::<list::ExtForeignToplevelListV1, _, _>(handle, 1..=1, ())?;
    queue.roundtrip(&mut state)?;
    eprintln!("list bound {}", state.listed);

    for command in std::io::stdin().lock().lines() {
        match command?.as_str() {
            "r" => {
                queue.roundtrip(&mut state)?;
                eprintln!("list {}", state.listed);
            }
            "w" => {
                while state.listed == 0 {
                    queue.blocking_dispatch(&mut state)?;
                }

                eprintln!("list listed {}", state.listed);
            }
            "x" => break,
            other => return Err(format!("unknown command {other}").into()),
        }
    }

    Ok(())
}

delegate_noop!(List: ignore handle::ExtForeignToplevelHandleV1);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for List {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<list::ExtForeignToplevelListV1, ()> for List {
    fn event(
        state: &mut Self,
        _: &list::ExtForeignToplevelListV1,
        event: list::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let list::Event::Toplevel { .. } = event {
            state.listed += 1;
        }
    }

    wayland_client::event_created_child!(List, list::ExtForeignToplevelListV1, [
        list::EVT_TOPLEVEL_OPCODE => (handle::ExtForeignToplevelHandleV1, ()),
    ]);
}
