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
fn attached_commands_reach_the_service_until_the_bus_is_removed() {
    let Some(bus) = stilra_dbus::testing::TestBus::start() else {
        return;
    };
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
