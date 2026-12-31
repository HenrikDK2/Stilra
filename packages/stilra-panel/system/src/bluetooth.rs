pub use stilra_bluetooth::{DeviceAction, PairingPrompt, Snapshot as Bluetooth};

use crate::{System, unavailable};
use std::io;

impl System {
    pub fn bluetooth(&self) -> Option<Bluetooth<'_>> {
        self.bluetooth.as_ref()?.current()
    }

    pub fn toggle_bluetooth(&mut self) -> io::Result<()> {
        self.with_bluetooth(stilra_bluetooth::Bluetooth::toggle_power)
    }

    pub fn bluetooth_discovery(&mut self, start: bool) -> io::Result<()> {
        self.with_bluetooth(|service, bus| service.set_discovery(bus, start))
    }

    pub fn bluetooth_device(&mut self, path: &str, action: DeviceAction) -> io::Result<()> {
        self.with_bluetooth(|service, bus| service.device_action(bus, path, action))
    }

    fn with_bluetooth(
        &mut self,
        action: impl FnOnce(
            &mut stilra_bluetooth::Bluetooth,
            &mut stilra_dbus::Connection,
        ) -> io::Result<()>,
    ) -> io::Result<()> {
        let service = self.bluetooth.as_mut().ok_or_else(unavailable)?;
        let bus = self.bus.as_mut().ok_or_else(unavailable)?;
        action(service, bus)
    }

    pub fn pairing_prompt(&self) -> Option<(&str, u32, PairingPrompt)> {
        self.bluetooth.as_ref()?.pairing_prompt()
    }

    pub fn answer_pairing(&mut self, serial: u32, answer: Option<&str>) -> io::Result<()> {
        if let (Some(bluetooth), Some(bus)) = (&mut self.bluetooth, &mut self.bus) {
            bluetooth.answer_pairing(bus, serial, answer)?;
        }

        Ok(())
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn disconnected_commands_fail_but_a_late_pairing_answer_is_harmless() {
    let mut system = System::with_bus(None, std::path::Path::new("/nonexistent")).unwrap();
    for result in [
        system.toggle_bluetooth(),
        system.bluetooth_discovery(false),
        system.bluetooth_device("/example", DeviceAction::Connect),
    ] {
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
    }
    system.answer_pairing(42, None).unwrap();
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn attached_commands_reach_the_service_until_the_bus_is_removed() {
    let bus = stilra_dbus::testing::TestBus::start()
        .expect("service test requires a private D-Bus daemon");
    let mut system =
        System::with_bus(Some(bus.peer().bus), std::path::Path::new("/nonexistent")).unwrap();
    // Stopping discovery with no session owned by this adapter is a no-op.
    system.bluetooth_discovery(false).unwrap();
    system.bus = None;
    assert_eq!(
        system.bluetooth_discovery(false).unwrap_err().kind(),
        io::ErrorKind::NotConnected
    );
    system.answer_pairing(42, None).unwrap();
}

/// Closing the popup right after starting a scan must still end the scan.
#[test]
#[expect(
    clippy::unwrap_used,
    clippy::let_underscore_must_use,
    reason = "tests assert via unwrap and clean up fixtures"
)]
fn a_stop_during_the_start_of_discovery_follows_its_reply() {
    use stilra_dbus::{Kind, Value, testing};

    let bus = testing::TestBus::start().expect("service test requires a private D-Bus daemon");
    let mut bluez = bus.peer();
    let serial = bluez.bus.request_name("org.bluez", 0).unwrap();
    bluez.reply(serial);
    let mut objects = testing::FixtureObjects::new("/");
    objects.insert(
        "/adapter",
        "org.bluez.Adapter1",
        [("Powered", Value::Bool(true))],
    );
    let (sender, calls) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Some(call) = bluez.receive_until_closed(|message| message.kind == Kind::Call) {
            let answer = objects.reply(&call).unwrap_or_else(|| {
                let _ = sender.send(call.member.clone().unwrap_or_default());
                call.reply(vec![])
            });
            bluez.bus.send(answer).unwrap();
        }
    });
    let mut client = bus.peer();
    let mut service = stilra_bluetooth::Bluetooth::attach(&mut client.bus).unwrap();
    let dispatch = |service: &mut stilra_bluetooth::Bluetooth,
                    client: &mut testing::ScriptedPeer| {
        let mut message = client.receive(|_| true);
        service.dispatch(&mut client.bus, &mut message).unwrap();
    };

    while service.current().is_none() {
        dispatch(&mut service, &mut client);
    }

    service.set_discovery(&mut client.bus, true).unwrap();
    service.set_discovery(&mut client.bus, false).unwrap();
    // The replies to both calls.
    dispatch(&mut service, &mut client);
    dispatch(&mut service, &mut client);
    let calls: Vec<String> = calls.try_iter().collect();
    assert_eq!(calls, ["StartDiscovery", "StopDiscovery"]);
}
