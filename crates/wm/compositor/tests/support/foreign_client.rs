use super::*;
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1 as ext_handle, ext_foreign_toplevel_list_v1 as ext_list,
};

use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1 as wlr_handle, zwlr_foreign_toplevel_manager_v1 as wlr_list,
};

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "probe records independent protocol state flags"
)]
struct Probe {
    handle: Option<wlr_handle::ZwlrForeignToplevelHandleV1>,
    title: String,
    ext_title: String,
    ext_app_id: String,
    app_id: String,
    identifier: String,
    ext_done: usize,
    closed: usize,
    active: bool,
    fullscreen: bool,
    on_output: bool,
    ready: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Probe {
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
delegate_noop!(Probe: ignore wl_output::WlOutput);
delegate_noop!(Probe: ignore wl_seat::WlSeat);

impl Dispatch<wlr_list::ZwlrForeignToplevelManagerV1, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &wlr_list::ZwlrForeignToplevelManagerV1,
        event: wlr_list::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wlr_list::Event::Toplevel { toplevel } = event {
            assert!(probe.handle.replace(toplevel).is_none());
        }
    }
    wayland_client::event_created_child!(
        Probe,
        wlr_list::ZwlrForeignToplevelManagerV1,
        [0 => (wlr_handle::ZwlrForeignToplevelHandleV1, ())]
    );
}

impl Dispatch<ext_list::ExtForeignToplevelListV1, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &ext_list::ExtForeignToplevelListV1,
        _: ext_list::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
    wayland_client::event_created_child!(
        Probe,
        ext_list::ExtForeignToplevelListV1,
        [0 => (ext_handle::ExtForeignToplevelHandleV1, ())]
    );
}

impl Dispatch<ext_handle::ExtForeignToplevelHandleV1, ()> for Probe {
    fn event(
        probe: &mut Self,
        handle: &ext_handle::ExtForeignToplevelHandleV1,
        event: ext_handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_handle::Event::Identifier { identifier } => {
                assert!(!identifier.is_empty());

                if !probe.identifier.is_empty() {
                    assert_eq!(identifier, probe.identifier);
                }

                probe.identifier = identifier;
            }
            ext_handle::Event::Title { title } => probe.ext_title = title,
            ext_handle::Event::AppId { app_id } => probe.ext_app_id = app_id,
            ext_handle::Event::Done => probe.ext_done += 1,
            ext_handle::Event::Closed => {
                probe.closed += 1;
                handle.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<wlr_handle::ZwlrForeignToplevelHandleV1, ()> for Probe {
    fn event(
        probe: &mut Self,
        handle: &wlr_handle::ZwlrForeignToplevelHandleV1,
        event: wlr_handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wlr_handle::Event::*;

        match event {
            Title { title } => probe.title = title,
            AppId { app_id } => probe.app_id = app_id,
            State { state } => {
                let has = |flag| {
                    state
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|bytes| u32::from_ne_bytes(*bytes) == flag as u32)
                };

                probe.active = has(wlr_handle::State::Activated);
                probe.fullscreen = has(wlr_handle::State::Fullscreen);
            }
            OutputEnter { .. } => probe.on_output = true,
            OutputLeave { .. } => probe.on_output = false,
            Done => probe.ready = true,
            Closed => {
                probe.closed += 1;
                handle.destroy();
            }
            _ => {}
        }
    }
}

pub(super) fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Probe>(&connection)?;
    let q = &queue.handle();
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(q, 1..=5, ())?;
    globals.bind::<wl_output::WlOutput, _, _>(q, 1..=4, ())?;
    globals.bind::<ext_list::ExtForeignToplevelListV1, _, _>(q, 1..=1, ())?;
    globals.bind::<ext_list::ExtForeignToplevelListV1, _, _>(q, 1..=1, ())?;
    globals.bind::<wlr_list::ZwlrForeignToplevelManagerV1, _, _>(q, 1..=3, ())?;
    let mut probe = Probe::default();
    queue.roundtrip(&mut probe)?;
    assert!(probe.ready && probe.ext_done >= 2 && !probe.identifier.is_empty());

    if mode == "foreign-x11" {
        while probe.title != "X11 panel flow" || probe.ext_title != probe.title {
            queue.blocking_dispatch(&mut probe)?;
        }

        return Ok(());
    }

    assert_eq!(probe.app_id, "panel-flow");
    assert_eq!(probe.ext_app_id, probe.app_id);
    assert!(probe.active && probe.on_output);
    eprintln!("listed");

    while probe.active || probe.on_output {
        queue.blocking_dispatch(&mut probe)?;
    }

    let handle = probe.handle.clone().unwrap();
    handle.activate(&seat);

    while !probe.active || !probe.on_output {
        queue.blocking_dispatch(&mut probe)?;
    }

    handle.set_fullscreen(None);

    while !probe.fullscreen {
        queue.blocking_dispatch(&mut probe)?;
    }

    handle.unset_fullscreen();

    while probe.fullscreen {
        queue.blocking_dispatch(&mut probe)?;
    }

    eprintln!("activated");

    while probe.title != "Renamed" || probe.ext_title != probe.title {
        queue.blocking_dispatch(&mut probe)?;
    }

    queue.roundtrip(&mut probe)?;
    assert_eq!(probe.app_id, "renamed-app");
    assert_eq!(probe.ext_app_id, probe.app_id);
    assert_eq!(probe.ext_done, 4);
    handle.close();

    while probe.closed != 3 {
        queue.blocking_dispatch(&mut probe)?;
    }

    Ok(())
}
