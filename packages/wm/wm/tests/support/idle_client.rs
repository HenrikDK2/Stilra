//! Idle and output power modes of the protocols client.
//!
//! `proto-idle-notify <ms> [input]`: asks for an idle notification (`input`: ignoring
//! inhibitors); prints `idle ready`, then `idle idled` and `idle resumed` as events arrive.
//! `proto-idle-inhibit`: maps a window with an idle inhibitor; prints `idle inhibiting`.
//! `proto-output-power <on|off>`: sets the output power mode; prints `power <mode>` for every
//! mode event.
use super::protocols_client::{Probe, map_window};
use super::*;
use wayland_client::{WEnum, globals::GlobalList};
use wayland_protocols::{
    ext::idle_notify::v1::client::{
        ext_idle_notification_v1 as notification, ext_idle_notifier_v1 as notifier,
    },
    wp::idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1 as inhibit_manager, zwp_idle_inhibitor_v1 as inhibitor,
    },
};

use wayland_protocols_wlr::output_power_management::v1::client::{
    zwlr_output_power_manager_v1 as power_manager, zwlr_output_power_v1 as power,
};

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

/// Events that arrived before `idle ready` was printed; flows read them after it.
static EARLY: std::sync::Mutex<Option<Vec<&'static str>>> = std::sync::Mutex::new(Some(Vec::new()));

/// Prints an event line, or holds it until `ready` when setup is not finished.
fn report(text: &'static str) {
    match EARLY.lock().unwrap().as_mut() {
        Some(early) => early.push(text),
        None => eprintln!("{text}"),
    }
}

/// Prints `idle ready`, then the events held back during setup.
fn ready() {
    eprintln!("idle ready");

    for text in EARLY.lock().unwrap().take().unwrap_or_default() {
        eprintln!("{text}");
    }
}

/// Dispatches events until the flow kills the client.
fn serve(queue: &mut Queue, probe: &mut Probe) -> Result<(), Error> {
    loop {
        queue.blocking_dispatch(probe)?;
    }
}

pub(super) fn notify(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let manager: notifier::ExtIdleNotifierV1 = globals.bind(q, 1..=2, ())?;
    let timeout: u32 = std::env::args().nth(2).ok_or("timeout")?.parse()?;

    let _watch = if std::env::args().nth(3).as_deref() == Some("input") {
        manager.get_input_idle_notification(timeout, &seat, q, ())
    } else {
        manager.get_idle_notification(timeout, &seat, q, ())
    };

    queue.roundtrip(probe)?;
    ready();

    serve(queue, probe)
}

pub(super) fn inhibit(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let manager: inhibit_manager::ZwpIdleInhibitManagerV1 = globals.bind(q, 1..=1, ())?;
    let (surface, _toplevel, _file) = map_window(globals, queue, probe)?;
    let _inhibitor = manager.create_inhibitor(&surface, q, ());

    queue.roundtrip(probe)?;
    eprintln!("idle inhibiting");

    serve(queue, probe)
}

pub(super) fn output_power(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let manager: power_manager::ZwlrOutputPowerManagerV1 = globals.bind(q, 1..=1, ())?;
    let output: wl_output::WlOutput = globals.bind(q, 1..=4, ())?;
    let object = manager.get_output_power(&output, q, ());

    // The initial mode event arrives before the request is sent.
    queue.roundtrip(probe)?;

    match std::env::args().nth(2).as_deref() {
        Some("off") => object.set_mode(power::Mode::Off),
        Some("on") => object.set_mode(power::Mode::On),
        Some("watch") => {}
        other => return Err(format!("power mode {other:?}").into()),
    }

    queue.roundtrip(probe)?;

    serve(queue, probe)
}

impl Dispatch<notification::ExtIdleNotificationV1, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &notification::ExtIdleNotificationV1,
        event: notification::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            notification::Event::Idled => report("idle idled"),
            notification::Event::Resumed => report("idle resumed"),
            _ => {}
        }
    }
}

impl Dispatch<power::ZwlrOutputPowerV1, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &power::ZwlrOutputPowerV1,
        event: power::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let power::Event::Mode { mode } = event {
            match mode {
                WEnum::Value(power::Mode::On) => eprintln!("power on"),
                WEnum::Value(power::Mode::Off) => eprintln!("power off"),
                _ => {}
            }
        }
    }
}

delegate_noop!(Probe: ignore notifier::ExtIdleNotifierV1);
delegate_noop!(Probe: ignore inhibit_manager::ZwpIdleInhibitManagerV1);
delegate_noop!(Probe: ignore inhibitor::ZwpIdleInhibitorV1);
delegate_noop!(Probe: ignore power_manager::ZwlrOutputPowerManagerV1);
delegate_noop!(Probe: ignore wl_output::WlOutput);
