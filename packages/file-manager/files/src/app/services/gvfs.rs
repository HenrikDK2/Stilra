use std::io;

use stilra_app::{Runtime, system_bus::ServiceEvent};
use stilra_dbus::{Connection, Kind, Message, Service, ServiceBus};
use stilra_sys::time::monotonic_ns;

use super::App;

const TRACKER: &str = "org.gtk.vfs.MountTracker";

pub(super) struct MountTracker;

impl Service for MountTracker {
    type Event = bool;
    const BUS: ServiceBus = ServiceBus::Session;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        bus.add_match(&format!(
            "type='signal',sender='org.gtk.vfs.Daemon',interface='{TRACKER}'"
        ))?;
        Ok(Self)
    }

    fn on_message(&mut self, _: &mut Connection, message: &mut Message) -> io::Result<bool> {
        Ok(message.kind == Kind::Signal
            && message.interface.as_deref() == Some(TRACKER)
            && matches!(message.member.as_deref(), Some("Mounted" | "Unmounted")))
    }
}

impl App {
    pub(in crate::app) fn register_gvfs(&mut self, runtime: &Runtime<'static, Self>) {
        if let Ok(link) = runtime.prepare_service::<MountTracker>() {
            link.on_event(|app, event| {
                if matches!(
                    event,
                    ServiceEvent::Message(true) | ServiceEvent::Reconnected
                ) {
                    // The FUSE daemon also consumes this signal. Give it time
                    // to update the directory before the worker reads it.
                    app.services.gvfs_due = Some(monotonic_ns() + 250_000_000);
                }
            });
            self.services.gvfs = Some(link);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_dbus::testing::TestBus;

    #[test]
    fn mount_tracker_observes_disconnect_and_reconnect_on_private_bus() {
        let Some(bus) = TestBus::start() else {
            return;
        };
        let mut daemon = bus.peer();
        let serial = daemon.bus.request_name("org.gtk.vfs.Daemon", 0).unwrap();
        daemon.reply(serial);

        let mut files = bus.peer();
        let mut tracker = MountTracker::attach_bus(&mut files.bus).unwrap();
        files.receive(|message| message.kind == Kind::Return);

        for member in ["Mounted", "Unmounted", "Mounted"] {
            daemon
                .bus
                .send(Message::signal(
                    "/org/gtk/vfs/mounttracker",
                    TRACKER,
                    member,
                    vec![],
                ))
                .unwrap();
            daemon.bus.flush().unwrap();
            let mut event = files.receive(|message| message.member.as_deref() == Some(member));
            assert!(tracker.on_message(&mut files.bus, &mut event).unwrap());
        }
    }
}
