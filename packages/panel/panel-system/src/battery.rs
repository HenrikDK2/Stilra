use crate::{Change, System};
use stilra_dbus::Value;

/// UPower object that aggregates all batteries.
pub(crate) const DISPLAY: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
pub(crate) const DEVICE: &str = "org.freedesktop.UPower.Device";

/// UPower `Type` of a battery device.
const TYPE_BATTERY: u32 = 2;

/// UPower `State` values.
const STATE_CHARGING: u32 = 1;
const STATE_PENDING_CHARGE: u32 = 5;

/// UPower `WarningLevel` values: low, critical, action.
const WARNING_LOW: u32 = 3;
const WARNING_ACTION: u32 = 5;

/// Snapshot of the aggregate battery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
    pub low: bool,
    /// Seconds until empty, when discharging.
    pub time_to_empty: Option<i64>,
    /// Seconds until full, when charging.
    pub time_to_full: Option<i64>,
}

impl System {
    pub fn battery(&self) -> Option<Battery> {
        let props = self.objects(Change::Battery).get(DISPLAY, DEVICE)?;

        if props.flag("IsPresent") == Some(false) {
            return None;
        }

        // The aggregate reports a non-battery type (line power, unknown) without a battery.
        if props
            .number("Type")
            .is_some_and(|kind| kind != TYPE_BATTERY)
        {
            return None;
        }

        let Value::Double(percent) = props.get("Percentage")? else {
            return None;
        };

        let positive_seconds = |key| match props.get(key) {
            Some(Value::I64(seconds)) if *seconds > 0 => Some(*seconds),
            _ => None,
        };

        let state = props.number("State");
        let warning_level = props.number("WarningLevel");

        Some(Battery {
            percent: *percent,
            charging: matches!(state, Some(STATE_CHARGING | STATE_PENDING_CHARGE)),
            low: matches!(warning_level, Some(WARNING_LOW..=WARNING_ACTION)),
            time_to_empty: positive_seconds("TimeToEmpty"),
            time_to_full: positive_seconds("TimeToFull"),
        })
    }
}
