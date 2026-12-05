pub use stilra_bluetooth::{DeviceAction, PairingPrompt, Snapshot as Bluetooth};

use crate::{System, unavailable};
use std::io;

impl System {
    pub fn bluetooth(&self) -> Option<Bluetooth<'_>> {
        self.bluetooth.as_ref()?.current()
    }

    pub fn toggle_bluetooth(&mut self) -> io::Result<()> {
        self.bluetooth
            .as_mut()
            .ok_or_else(unavailable)?
            .toggle_power(self.bus.as_mut().ok_or_else(unavailable)?)
    }

    pub fn bluetooth_discovery(&mut self, start: bool) -> io::Result<()> {
        self.bluetooth
            .as_mut()
            .ok_or_else(unavailable)?
            .set_discovery(self.bus.as_mut().ok_or_else(unavailable)?, start)
    }

    pub fn bluetooth_device(&mut self, path: &str, action: DeviceAction) -> io::Result<()> {
        self.bluetooth
            .as_mut()
            .ok_or_else(unavailable)?
            .device_action(self.bus.as_mut().ok_or_else(unavailable)?, path, action)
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
