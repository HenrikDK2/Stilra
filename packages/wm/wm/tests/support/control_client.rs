//! Data-control clients for the clipboard flows: `control-ext` and `control-wlr`, one per
//! protocol, same behavior. Arguments after the mode:
//! - `listen`: prints `control ready` once bound, then `control selection <mime> <content>` for
//!   every selection (`none` when cleared). `<content>` is the text of a `text/*` selection, `png`
//!   for a PNG image, else `<n> bytes`. The first offered mime is read.
//! - `set <text>`: becomes the selection owner offering `text/plain`, prints `control set`,
//!   answers every paste with the text, prints `control cancelled` and exits when replaced.
//! - `clear`: clears the selection, prints `control cleared`.
//! - `listen` also prints `control primary <mime> <content>` (or `none`) for every primary
//!   selection; `set-primary <text>` and `clear-primary` are `set` and `clear` for primary
//!   (`control set-primary`, `control cleared-primary`; the cancel line is the same).
use std::{
    io::{Read, Write},
    os::fd::AsFd,
};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};

macro_rules! control_client {
    ($name:ident, $device:path, $Device:path, $source:path, $Source:path,
     $offer:path, $Offer:path, $Manager:path, version $version:expr) => {
        mod $name {
            use super::*;
            use $device as device;
            use $source as source;
            use $offer as offer;
            use $Device as Device;
            use $Manager as Manager;
            use $Offer as Offer;
            use $Source as Source;

            #[derive(Default)]
            struct Control {
                /// Mime types of the offer announced last.
                mimes: Vec<String>,
                text: String,
                cancelled: bool,
                /// `set` mode: the selection is ours.
                serving: bool,
                connection: Option<Connection>,
            }

            pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
                let connection = Connection::connect_to_env()?;
                let (globals, mut queue) = registry_queue_init::<Control>(&connection)?;
                let handle = &queue.handle();
                let seat: wl_seat::WlSeat = globals.bind(handle, 1..=5, ())?;
                let manager: Manager = globals.bind(handle, 1..=$version, ())?;
                let device = manager.get_data_device(&seat, handle, ());
                let mut state = Control::default();
                state.connection = Some(connection.clone());

                match args.first().map(String::as_str) {
                    Some("listen") => {
                        queue.roundtrip(&mut state)?;
                        eprintln!("control ready");

                        loop {
                            queue.blocking_dispatch(&mut state)?;
                        }
                    }
                    Some("set") => {
                        state.serving = true;
                        state.text = args.get(1).cloned().unwrap_or_default();
                        let source = manager.create_data_source(handle, ());
                        source.offer("text/plain".into());
                        device.set_selection(Some(&source));
                        queue.roundtrip(&mut state)?;
                        eprintln!("control set");

                        while !state.cancelled {
                            queue.blocking_dispatch(&mut state)?;
                        }

                        eprintln!("control cancelled");
                    }
                    Some("set-primary") => {
                        state.serving = true;
                        state.text = args.get(1).cloned().unwrap_or_default();
                        let source = manager.create_data_source(handle, ());
                        source.offer("text/plain".into());
                        device.set_primary_selection(Some(&source));
                        queue.roundtrip(&mut state)?;
                        eprintln!("control set-primary");

                        while !state.cancelled {
                            queue.blocking_dispatch(&mut state)?;
                        }

                        eprintln!("control cancelled");
                    }
                    Some("clear-primary") => {
                        device.set_primary_selection(None);
                        queue.roundtrip(&mut state)?;
                        eprintln!("control cleared-primary");
                    }
                    Some("clear") => {
                        device.set_selection(None);
                        queue.roundtrip(&mut state)?;
                        eprintln!("control cleared");
                    }
                    other => return Err(format!("unknown control command {other:?}").into()),
                }

                Ok(())
            }

            /// Reads the first offered mime of `offer` and prints it.
            fn read(
                state: &Control,
                offer: &Offer,
                kind: &str,
            ) -> Result<(), Box<dyn std::error::Error>> {
                let mime = state.mimes.first().ok_or("offer without mime")?;
                let (mut input, output) = std::os::unix::net::UnixStream::pair()?;
                offer.receive(mime.clone(), output.as_fd());
                state.connection.as_ref().ok_or("no connection")?.flush()?;
                drop(output);

                let mut bytes = Vec::new();
                input.read_to_end(&mut bytes)?;

                let content = if mime.starts_with("text/") {
                    String::from_utf8_lossy(&bytes).into_owned()
                } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                    "png".to_owned()
                } else {
                    format!("{} bytes", bytes.len())
                };

                eprintln!("control {kind} {mime} {content}");

                Ok(())
            }

            delegate_noop!(Control: ignore wl_seat::WlSeat);
            delegate_noop!(Control: ignore Manager);

            impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Control {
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

            impl Dispatch<Device, ()> for Control {
                fn event(
                    state: &mut Self,
                    _: &Device,
                    event: device::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        device::Event::DataOffer { .. } => state.mimes.clear(),
                        // A setter would read its own source and block its dispatch loop.
                        device::Event::Selection { id: Some(_) } if state.serving => {}
                        device::Event::Selection { id: Some(offer) } => {
                            read(state, &offer, "selection").expect("read selection");
                        }
                        device::Event::Selection { id: None } => {
                            eprintln!("control selection none");
                        }
                        device::Event::PrimarySelection { id: Some(_) } if state.serving => {}
                        device::Event::PrimarySelection { id: Some(offer) } => {
                            read(state, &offer, "primary").expect("read primary");
                        }
                        device::Event::PrimarySelection { id: None } => {
                            eprintln!("control primary none");
                        }
                        _ => {}
                    }
                }

                wayland_client::event_created_child!(Control, Device, [
                    device::EVT_DATA_OFFER_OPCODE => (Offer, ()),
                ]);
            }

            impl Dispatch<Offer, ()> for Control {
                fn event(
                    state: &mut Self,
                    _: &Offer,
                    event: offer::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    if let offer::Event::Offer { mime_type } = event {
                        state.mimes.push(mime_type);
                    }
                }
            }

            impl Dispatch<Source, ()> for Control {
                fn event(
                    state: &mut Self,
                    _: &Source,
                    event: source::Event,
                    _: &(),
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    match event {
                        source::Event::Send { fd, .. } => {
                            let mut file = std::fs::File::from(fd);
                            file.write_all(state.text.as_bytes()).expect("write paste");
                        }
                        source::Event::Cancelled => state.cancelled = true,
                        _ => {}
                    }
                }
            }
        }
    };
}

use wayland_protocols::ext::data_control::v1::client as ext_protocol;
use wayland_protocols_wlr::data_control::v1::client as wlr_protocol;

control_client!(
    ext,
    ext_protocol::ext_data_control_device_v1,
    ext_protocol::ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_protocol::ext_data_control_source_v1,
    ext_protocol::ext_data_control_source_v1::ExtDataControlSourceV1,
    ext_protocol::ext_data_control_offer_v1,
    ext_protocol::ext_data_control_offer_v1::ExtDataControlOfferV1,
    ext_protocol::ext_data_control_manager_v1::ExtDataControlManagerV1,
    version 1
);

control_client!(
    wlr,
    wlr_protocol::zwlr_data_control_device_v1,
    wlr_protocol::zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    wlr_protocol::zwlr_data_control_source_v1,
    wlr_protocol::zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    wlr_protocol::zwlr_data_control_offer_v1,
    wlr_protocol::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    wlr_protocol::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    version 2
);

/// Runs `control-ext <command>` or `control-wlr <command>`.
pub fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(2).collect();

    match mode {
        "control-ext" => ext::run(&args),
        "control-wlr" => wlr::run(&args),
        other => Err(format!("unknown control mode {other}").into()),
    }
}
