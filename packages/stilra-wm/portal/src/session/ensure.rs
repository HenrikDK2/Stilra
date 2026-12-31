//! `wm-portal --ensure`: the D-Bus activation fallback. Asks wm to spawn the
//! portal through `wm_share_launcher_v1`, then waits until the portal's name
//! has an owner (exit 0) or 5 s pass (exit 1). Activation never sees this
//! process exit before the name exists.
use crate::dbus::portal::NAME;
use wm_portal_core::compositor::protocol::launcher::wm_share_launcher_v1::{
    self, WmShareLauncherV1,
};

use std::{error::Error, io, os::fd::AsFd};
use stilra_dbus::{Connection, Kind, Message, Value, owner_changed_rule};
use wayland_client::{
    Dispatch, EventQueue, QueueHandle,
    backend::WaylandError,
    protocol::{
        wl_callback::{self, WlCallback},
        wl_registry::{self, WlRegistry},
    },
};

use stilra_sys::event::{Poll, Timer};

const TIMEOUT_NS: u64 = 5_000_000_000;
const BUS_TOKEN: u64 = 1;
const TIMER_TOKEN: u64 = 2;
const WAYLAND_TOKEN: u64 = 3;

const BUS_NAME: &str = "org.freedesktop.DBus";

/// Serial of the GetNameOwner call: Hello is 1, AddMatch 2.
const OWNER_SERIAL: u32 = 3;

/// True once the portal name has an owner, false on timeout.
pub fn ensure() -> io::Result<bool> {
    stilra_app::profiling::start_one_shot();
    stilra_app::profiling::stage("service:portal-ensure", [0; 3], wait_for_owner)
}

/// Exit status for `--ensure`. A portal that never appears (typically because the compositor
/// is gone) is a warning, not a fatal error: it writes no crash log, and the non-zero status
/// still tells D-Bus activation that the name was not acquired.
pub fn exit_status(appeared: bool) -> i32 {
    if appeared {
        return 0;
    }

    stilra_log::warn!(
        "app",
        "wm-portal --ensure: the portal did not appear (compositor absent or not responding)"
    );

    1
}

fn wait_for_owner() -> io::Result<bool> {
    let mut bus = Connection::session()?;

    let rule = owner_changed_rule(NAME);

    bus.add_match(&rule)?;

    let serial = bus.send(Message::bus(
        "GetNameOwner",
        vec![Value::String(NAME.into())],
    ))?;

    debug_assert_eq!(serial, OWNER_SERIAL);

    // Armed first: a stuck compositor cannot stretch the 5 s bound.
    let timer = Timer::new()?;
    let poll = Poll::new()?;

    timer.set(TIMEOUT_NS / time_scale())?;
    poll.watch(bus.as_fd(), BUS_TOKEN)?;
    timer.watch(&poll, TIMER_TOKEN)?;

    // Kept alive until exit; only its fd leaves the poll set once done.
    let mut spawn = match Spawn::connect() {
        Ok(spawn) => {
            poll.watch(spawn.connection.as_fd(), WAYLAND_TOKEN)?;
            Some(spawn)
        }
        Err(error) => {
            spawn_failed(error.as_ref());
            None
        }
    };

    loop {
        poll.interest(bus.as_fd(), BUS_TOKEN, true, bus.wants_write())?;

        match poll.wait()? {
            TIMER_TOKEN => return Ok(false),
            WAYLAND_TOKEN => {
                if let Some(request) = spawn.as_mut()
                    && !request.advance()
                {
                    poll.unwatch(request.connection.as_fd())?;
                }

                continue;
            }
            _ => {}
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
/// Only the bus itself may say so.
fn names_owner(message: &Message, owner_serial: u32) -> bool {
    if message.sender.as_deref() != Some(BUS_NAME) {
        return false;
    }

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
pub(crate) fn time_scale() -> u64 {
    u64::from(stilra_os::time::scale())
}

fn spawn_failed(error: &(dyn Error + 'static)) {
    let message = format!("wm-portal --ensure: cannot ask wm to start the portal: {error}");

    // The compositor closing its socket is session shutdown, not a fault.
    if compositor_gone(error) {
        stilra_log::info!("app", "{message}");
    } else {
        stilra_log::warn!("app", "{message}");
    }
}

/// An I/O error in the chain says the peer reset or closed the connection.
fn compositor_gone(error: &(dyn Error + 'static)) -> bool {
    let mut next = Some(error);

    while let Some(error) = next {
        if let Some(error) = error.downcast_ref::<io::Error>()
            && matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionAborted
            )
        {
            return true;
        }

        // wayland-backend 0.3 exposes its inner I/O error only through cause().
        next = match error.downcast_ref::<WaylandError>() {
            Some(WaylandError::Io(inner)) => Some(inner),
            _ => error.source(),
        };
    }

    false
}

#[derive(Default)]
struct Launcher {
    global: Option<WmShareLauncherV1>,
    /// The sync after the registry request answered: all globals are known.
    registry_done: bool,
}

/// `ensure_portal` on the public Wayland display, driven by readiness in the
/// ensure loop so it never blocks past the timeout.
struct Spawn {
    connection: wayland_client::Connection,
    queue: EventQueue<Launcher>,
    launcher: Launcher,
}

impl Spawn {
    fn connect() -> Result<Self, Box<dyn Error>> {
        let connection = wayland_client::Connection::connect_to_env()?;
        let queue = connection.new_event_queue();
        let display = connection.display();

        display.get_registry(&queue.handle(), ());
        display.sync(&queue.handle(), ());
        connection.flush()?;

        Ok(Self {
            connection,
            queue,
            launcher: Launcher::default(),
        })
    }

    /// Reads and dispatches on readiness; false once the request went out or
    /// failed (logged).
    fn advance(&mut self) -> bool {
        match self.step() {
            Ok(waiting) => waiting,
            Err(error) => {
                spawn_failed(error.as_ref());
                false
            }
        }
    }

    fn step(&mut self) -> Result<bool, Box<dyn Error>> {
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
            }
        }

        self.queue.dispatch_pending(&mut self.launcher)?;

        if let Some(global) = self.launcher.global.take() {
            global.ensure_portal();
            global.destroy();
            self.connection.flush()?;

            return Ok(false);
        }

        if self.launcher.registry_done {
            return Err("wm_share_launcher_v1 missing".into());
        }

        Ok(true)
    }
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
            launcher.global = Some(registry.bind(name, 1, queue, ()));
        }
    }
}

impl Dispatch<WlCallback, ()> for Launcher {
    fn event(
        launcher: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &wayland_client::Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            launcher.registry_done = true;
        }
    }
}

impl Dispatch<WmShareLauncherV1, ()> for Launcher {
    fn event(
        _: &mut Self,
        _: &WmShareLauncherV1,
        _: wm_share_launcher_v1::Event,
        _: &(),
        _: &wayland_client::Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;

    #[test]
    fn wayland_reset_during_portal_activation_is_shutdown() {
        let reset = WaylandError::Io(io::ErrorKind::ConnectionReset.into());
        assert!(compositor_gone(&reset));
        assert!(compositor_gone(&wayland_client::DispatchError::Backend(
            reset
        )));
        let denied = WaylandError::Io(io::ErrorKind::PermissionDenied.into());
        assert!(!compositor_gone(&denied));
    }

    #[test]
    fn reset_and_closed_sockets_are_shutdown_not_faults() {
        for kind in [io::ErrorKind::ConnectionReset, io::ErrorKind::BrokenPipe] {
            assert!(compositor_gone(&io::Error::from(kind)), "{kind:?}");
        }

        assert!(!compositor_gone(&io::Error::from(
            io::ErrorKind::PermissionDenied
        )));
    }
}
