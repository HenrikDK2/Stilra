//! Scan noise: access points report new signal strengths.
use super::{AP, Network};
use stilra_dbus::{Connection, Value};

impl Network {
    /// Every access point but the connected one reports a new `Strength`, as NetworkManager
    /// does on every scan.
    pub(super) fn strength_noise(&mut self, bus: &mut Connection) {
        for point in &mut self.points {
            if self.active.as_deref() == Some(point.path.as_str()) {
                continue;
            }

            point.strength = if point.strength > 90 {
                30
            } else {
                point.strength + 1
            };
            let signal = self
                .objects
                .set(&point.path, AP, "Strength", Value::Byte(point.strength))
                .unwrap();
            bus.send(signal).unwrap();
        }
    }
}
