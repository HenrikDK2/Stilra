//! `wm-portal --ensure`: the D-Bus activation fallback. Asks wm to spawn the
//! portal through `wm_share_launcher_v1`, then waits until the portal's name
//! has an owner (exit 0) or 5 s pass (exit 1). Activation never sees this
//! process exit before the name exists.
use crate::{
    frontend::owner_changed_rule, portal::NAME,
    protocol::launcher::wm_share_launcher_v1::WmShareLauncherV1,
};

use shared_dbus::{Connection, Kind, Message, Value};
use std::{io, os::fd::AsFd};
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::wl_registry::{self, WlRegistry},
};

use wm_sys::event::{Poll, Timer};

const TIMEOUT_NS: u64 = 5_000_000_000;
const BUS_TOKEN: u64 = 1;
const TIMER_TOKEN: u64 = 2;

/// Serial of the GetNameOwner call: Hello is 1, AddMatch 2.
const OWNER_SERIAL: u32 = 3;

/// True once the portal name has an owner, false on timeout.
pub fn ensure() -> io::Result<bool> {
    let mut bus = Connection::session()?;

    let rule = owner_changed_rule(NAME);

    bus.add_match(&rule)?;

    let serial = bus.send(Message::bus(
        "GetNameOwner",
        vec![Value::String(NAME.into())],
    ))?;

    debug_assert_eq!(serial, OWNER_SERIAL);

    if let Err(error) = request_spawn() {
        eprintln!("wm-portal --ensure: cannot ask wm to start the portal: {error}");
    }

    let timer = Timer::new()?;
    let poll = Poll::new()?;

    timer.set(TIMEOUT_NS / time_scale())?;
    poll.watch(bus.as_fd(), BUS_TOKEN)?;
    poll.watch(timer.as_fd(), TIMER_TOKEN)?;

    loop {
        poll.interest(bus.as_fd(), BUS_TOKEN, true, bus.wants_write())?;

        if poll.wait()? == TIMER_TOKEN {
            return Ok(false);
        }

        bus.flush()?;

        if bus
            .poll_read()?
            .iter()
            .any(|message| names_owner(message, serial))
        {
            return Ok(true);
        }
    }
}

/// GetNameOwner success, or NameOwnerChanged giving the name a new owner.
fn names_owner(message: &Message, owner_serial: u32) -> bool {
    match (message.kind, message.body.as_slice()) {
        (Kind::Return, _) => message.reply_serial == Some(owner_serial),
        (Kind::Signal, [Value::String(name), _, Value::String(owner)]) => {
            message.member.as_deref() == Some("NameOwnerChanged")
                && name == NAME
                && !owner.is_empty()
        }
        _ => false,
    }
}

/// `WM_TEST_TIME_SCALE`: positive integer divisor of product timeouts.
fn time_scale() -> u64 {
    std::env::var("WM_TEST_TIME_SCALE")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|&scale| scale > 0)
        .unwrap_or(1)
}

#[derive(Default)]
struct Launcher(Option<WmShareLauncherV1>);

/// Sends `ensure_portal` on the public Wayland display.
fn request_spawn() -> Result<(), Box<dyn std::error::Error>> {
    let connection = wayland_client::Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let mut launcher = Launcher::default();

    connection.display().get_registry(&queue.handle(), ());
    queue.roundtrip(&mut launcher)?;

    let global = launcher.0.as_ref().ok_or("wm_share_launcher_v1 missing")?;

    global.ensure_portal();
    global.destroy();
    queue.roundtrip(&mut launcher)?;

    Ok(())
}

impl Dispatch<WlRegistry, ()> for Launcher {
    fn event(
        launcher: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &wayland_client::Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
            && interface == "wm_share_launcher_v1"
        {
            launcher.0 = Some(registry.bind(name, 1, queue, ()));
        }
    }
}

impl Dispatch<WmShareLauncherV1, ()> for Launcher {
    fn event(
        _: &mut Self,
        _: &WmShareLauncherV1,
        _: crate::protocol::launcher::wm_share_launcher_v1::Event,
        _: &(),
        _: &wayland_client::Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
