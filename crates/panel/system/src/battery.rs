use crate::{Change, System};
use shared_dbus::Value;
pub(crate) const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub(crate) const DEVICE: &str = "org.freedesktop.UPower.Device";
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
    pub low: bool,
    pub time_to_empty: Option<i64>,
    pub time_to_full: Option<i64>,
}

impl System {
    pub fn battery(&self) -> Option<Battery> {
        let props = self.objects(Change::Battery).get(DISPLAY, DEVICE)?;
        if props.flag("IsPresent") == Some(false) {
            return None;
        }
        let Value::Double(percent) = props.get("Percentage")? else {
            return None;
        };
        let seconds = |key| match props.get(key) {
            Some(Value::I64(v)) if *v > 0 => Some(*v),
            _ => None,
        };
        Some(Battery {
            percent: *percent,
            charging: matches!(props.number("State"), Some(1 | 5)),
            low: matches!(props.number("WarningLevel"), Some(3..=5)),
            time_to_empty: seconds("TimeToEmpty"),
            time_to_full: seconds("TimeToFull"),
        })
    }
}
