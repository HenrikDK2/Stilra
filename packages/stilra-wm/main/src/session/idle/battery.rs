//! Whether the machine runs on battery, for the `on-battery` timeout multiplier.

use std::{fs, path::Path};

const SUPPLIES: &str = "/sys/class/power_supply";

fn attribute(supply: &Path, name: &str) -> String {
    fs::read_to_string(supply.join(name)).unwrap_or_default()
}

/// True when a system battery can power the machine and mains is offline.
pub(super) fn on_battery() -> bool {
    // Test switch: `WM_TEST_ON_BATTERY=1` or `0` replaces the sysfs reading.
    if let Some(forced) = stilra_sys::test_var!("WM_TEST_ON_BATTERY") {
        return forced == "1";
    }

    on_battery_in(Path::new(SUPPLIES))
}

fn on_battery_in(supplies: &Path) -> bool {
    let Ok(entries) = fs::read_dir(supplies) else {
        return false;
    };

    let mut has_battery = false;

    for entry in entries.flatten() {
        let supply = entry.path();

        // Linux also lists wireless mice and other peripheral supplies here.
        if attribute(&supply, "scope").trim() == "Device" {
            continue;
        }

        match attribute(&supply, "type").trim() {
            "Battery" => {
                // Older drivers may omit both attributes. A battery that charges, is full or
                // holds its level has outside power, also where no "Mains" supply is listed,
                // as with some USB-C chargers.
                has_battery |= attribute(&supply, "present").trim() != "0"
                    && !matches!(
                        attribute(&supply, "status").trim(),
                        "Charging" | "Full" | "Not charging"
                    );
            }
            "Mains" if matches!(attribute(&supply, "online").trim(), "1" | "2") => {
                return false;
            }
            _ => {}
        }
    }

    has_battery
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn peripheral_and_absent_batteries_do_not_shorten_desktop_idle() {
        let supplies = stilra_test::Sandbox::new("idle-supplies");
        let mouse = supplies.create_dir("hidpp_battery_0");
        fs::write(mouse.join("type"), "Battery\n").unwrap();
        fs::write(mouse.join("scope"), "Device\n").unwrap();
        fs::write(mouse.join("status"), "Discharging\n").unwrap();
        assert!(!on_battery_in(supplies.path()));

        let laptop = supplies.create_dir("BAT0");
        fs::write(laptop.join("type"), "Battery\n").unwrap();
        fs::write(laptop.join("present"), "0\n").unwrap();
        assert!(!on_battery_in(supplies.path()));
        fs::write(laptop.join("present"), "1\n").unwrap();
        assert!(on_battery_in(supplies.path()));
    }

    #[stilra_unit::test]
    fn idle_uses_available_system_batteries_when_mains_is_offline() {
        let supplies = stilra_test::Sandbox::new("idle-mixed");
        let primary = supplies.create_dir("BAT0");
        fs::write(primary.join("type"), "Battery\n").unwrap();
        fs::write(primary.join("status"), "Charging\n").unwrap();
        assert!(!on_battery_in(supplies.path()));

        for held in ["Full\n", "Not charging\n"] {
            fs::write(primary.join("status"), held).unwrap();
            assert!(!on_battery_in(supplies.path()), "a USB-C charger: {held}");
        }

        let second = supplies.create_dir("BAT1");
        fs::write(second.join("type"), "Battery\n").unwrap();
        assert!(on_battery_in(supplies.path()));

        let ac = supplies.create_dir("AC");
        fs::write(ac.join("type"), "Mains\n").unwrap();
        fs::write(ac.join("online"), "2\n").unwrap();
        assert!(!on_battery_in(supplies.path()));
        fs::write(ac.join("scope"), "Device\n").unwrap();
        assert!(on_battery_in(supplies.path()));
    }
}

impl crate::state::State {
    pub(super) fn watch_supplies(&mut self) {
        use std::os::fd::AsFd;
        use stilra_sys_display::device::PowerSupplyMonitor;
        if self.session.idle.config.on_battery >= 1.0 {
            self.session.idle.supply = None;
        } else if self.session.idle.supply.is_none() {
            let supply = PowerSupplyMonitor::subscribe().and_then(|monitor| {
                self.sync.poll.watch(monitor.as_fd(), super::SUPPLY_TOKEN)?;
                Ok(monitor)
            });
            match supply {
                Ok(monitor) => self.session.idle.supply = Some(monitor),
                Err(error) => stilra_log::warn!("idle", "power supply events unavailable: {error}"),
            }
        }
    }

    pub(crate) fn idle_supply_changed(&mut self) {
        let Some(watch) = &self.session.idle.supply else {
            return;
        };
        match watch.changed() {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.session.idle.supply = None;
                stilra_log::warn!("idle", "power supply events stopped: {error}");
            }
        }
        self.idle_evaluate(stilra_sys::time::monotonic_ns());
    }
}
