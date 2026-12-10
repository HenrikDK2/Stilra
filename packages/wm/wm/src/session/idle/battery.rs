//! Whether the machine runs on battery, for the `on-battery` timeout multiplier.

use std::fs;

const SUPPLIES: &str = "/sys/class/power_supply";

fn mains_online(supply: &std::path::Path) -> bool {
    fs::read_to_string(supply.join("online")).is_ok_and(|online| online.trim() == "1")
}

/// True when a battery exists and no mains supply is online.
pub(super) fn on_battery() -> bool {
    // Test switch: `WM_TEST_ON_BATTERY=1` or `0` replaces the sysfs reading.
    if let Some(forced) = stilra_sys::test_var!("WM_TEST_ON_BATTERY") {
        return forced == "1";
    }

    let Ok(entries) = fs::read_dir(SUPPLIES) else {
        return false;
    };

    let mut has_battery = false;

    for entry in entries.flatten() {
        let kind = fs::read_to_string(entry.path().join("type")).unwrap_or_default();

        if kind.trim() == "Battery" {
            has_battery = true;
        }

        if kind.trim() == "Mains" && mains_online(&entry.path()) {
            return false;
        }
    }

    has_battery
}
