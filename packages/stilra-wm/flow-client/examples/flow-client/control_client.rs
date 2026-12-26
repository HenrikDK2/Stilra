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
use crate::selection::{self, Exchange, Target};
use std::{os::fd::AsFd, sync::OnceLock};
use stilra_wlclient::{ignore_registry, noop_core};
use wayland_client::Proxy;

use wayland_client::{
    Connection, Dispatch, QueueHandle, globals::registry_queue_init, protocol::wl_seat,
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

            struct Control {
                transfers: Exchange,
                text: String,
                cancelled: bool,
                /// `set` mode: the selection is ours.
                serving: bool,
            }

            pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
                let connection = Connection::connect_to_env()?;
                let (globals, mut queue) = registry_queue_init::<Control>(&connection)?;
                let handle = &queue.handle();
                let seat: wl_seat::WlSeat = globals.bind(handle, 1..=5, ())?;
                let manager: Manager = globals.bind(handle, 1..=$version, ())?;
                let device = manager.get_data_device(&seat, handle, ());
                let mut state = Control {
                    transfers: Exchange::new()?,
                    text: String::new(),
                    cancelled: false,
                    serving: false,
                };
                if matches!(args.first().map(String::as_str), Some("set-primary" | "clear-primary"))
                    && device.version() < $version {
                    return Err("primary selection unavailable".into());
                }

                match args.first().map(String::as_str) {
                    Some("listen") => {
                        queue.roundtrip(&mut state)?;
                        eprintln!("control ready");

                        state.serve(&mut queue)?;
                    }
                    Some("set") => {
                        state.serving = true;
                        state.text = args.get(1).cloned().unwrap_or_default();
                        let source = manager.create_data_source(handle, ());
                        source.offer("text/plain".into());
                        device.set_selection(Some(&source));
                        queue.roundtrip(&mut state)?;
                        eprintln!("control set");

                        state.serve(&mut queue)?;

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

                        state.serve(&mut queue)?;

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

            impl Control {
                fn serve(&mut self, queue: &mut wayland_client::EventQueue<Self>) -> Result<(), Box<dyn std::error::Error>> {
                    selection::drive(queue, self, |state| &mut state.transfers, |state| state.cancelled)
                }

                fn selected(&mut self, offer: Offer, kind: &'static str) {
                    if !self.serving {
                        let mime = offer.data::<OnceLock<String>>().and_then(OnceLock::get).expect("offer without mime");
                        let writer = self.transfers.receive(Target::Control(kind, mime.clone())).expect("receive selection");
                        offer.receive(mime.clone(), writer.as_fd());
                    }

                    offer.destroy();
                }
            }

            noop_core!(Control: wl_seat::WlSeat, Manager);

            ignore_registry!(Control);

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
                        device::Event::Selection { id: Some(offer) } => state.selected(offer, "selection"),
                        device::Event::Selection { id: None } => {
                            eprintln!("control selection none");
                        }
                        device::Event::PrimarySelection { id: Some(offer) } => state.selected(offer, "primary"),
                        device::Event::PrimarySelection { id: None } => {
                            eprintln!("control primary none");
                        }
                        _ => {}
                    }
                }

                wayland_client::event_created_child!(Control, Device, [
                    device::EVT_DATA_OFFER_OPCODE => (Offer, OnceLock::<String>::new()),
                ]);
            }

            impl Dispatch<Offer, OnceLock<String>> for Control {
                fn event(
                    _: &mut Self,
                    _: &Offer,
                    event: offer::Event,
                    first: &OnceLock<String>,
                    _: &Connection,
                    _: &QueueHandle<Self>,
                ) {
                    if let offer::Event::Offer { mime_type } = event {
                        first.get_or_init(|| mime_type);
                    }
                }
            }

            #[test]
            fn interleaved_offers_keep_their_own_first_mime() {
                struct Registry;
                wayland_client::delegate_noop!(Registry: ignore wayland_client::protocol::wl_registry::WlRegistry);
                let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
                let conn = Connection::from_socket(client).unwrap();
                let queue = conn.new_event_queue::<Control>();
                let handle = &queue.handle();
                let events = conn.new_event_queue::<Registry>();
                let registry = conn.display().get_registry(&events.handle(), ());
                let create = |id| registry.bind::<Offer, _, _>(id, 1, handle, OnceLock::<String>::new());
                let (first, second) = (create(1), create(2));
                let mut state = Control {
                    transfers: Exchange::new().unwrap(),
                    text: String::new(),
                    cancelled: false,
                    serving: false,
                };
                for (offer, mime) in [(&first, "text/plain"), (&second, "image/png"), (&first, "other")] {
                    let event = offer::Event::Offer { mime_type: mime.into() };
                    Control::event(&mut state, offer, event, offer.data().unwrap(), &conn, handle);
                }

                let mime = |offer: &Offer| offer.data::<OnceLock<String>>().unwrap().get().unwrap().clone();
                assert_eq!(mime(&first), "text/plain");
                assert_eq!(mime(&second), "image/png");
                state.selected(second.clone(), "primary");
                state.selected(first.clone(), "selection");
                assert!(!first.is_alive() && !second.is_alive());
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
                            state.transfers.send(fd, state.text.as_bytes()).expect("write paste");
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
