use stilra_dbus::{object_manager::Properties, proxy_properties};

proxy_properties! {
    struct DeviceFields {
        present: bool = "IsPresent" => Bool,
        kind: u32 = "Type" => U32,
        percent: f64 = "Percentage" => Double,
        state: u32 = "State" => U32,
        warning_level: u32 = "WarningLevel" => U32,
        time_to_empty: i64 = "TimeToEmpty" => I64,
        time_to_full: i64 = "TimeToFull" => I64,
    }
}

/// UPower `Type` of a battery device.
const TYPE_BATTERY: u32 = 2;

/// UPower `State` values.
const STATE_CHARGING: u32 = 1;
const STATE_PENDING_CHARGE: u32 = 5;

/// UPower `WarningLevel` values: low, critical, action.
const WARNING_LOW: u32 = 3;
const WARNING_ACTION: u32 = 5;

/// Snapshot of the aggregate battery.
///
/// ```
/// fn time_left(battery: stilra_upower::Battery) -> Option<i64> {
///     battery.time_to_empty
/// }
/// ```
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

pub(super) fn decode(props: &Properties) -> Option<Battery> {
    let device = DeviceFields::read(props);

    if device.present == Some(false) || device.kind.is_some_and(|kind| kind != TYPE_BATTERY) {
        return None;
    }

    Some(Battery {
        percent: device.percent?,
        charging: matches!(device.state, Some(STATE_CHARGING | STATE_PENDING_CHARGE)),
        low: matches!(device.warning_level, Some(WARNING_LOW..=WARNING_ACTION)),
        time_to_empty: device.time_to_empty.filter(|seconds| *seconds > 0),
        time_to_full: device.time_to_full.filter(|seconds| *seconds > 0),
    })
}
