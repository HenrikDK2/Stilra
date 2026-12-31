//! Double-click interval: Files `double-click`, else the desktop's GTK setting, else 500 ms.

use std::ops::RangeInclusive;

use stilra_desktop_entries::ini;
use stilra_os_api::xdg;

pub const DEFAULT_MS: u32 = 500;
pub const RANGE_MS: RangeInclusive<u32> = 200..=2000;

/// `gtk-double-click-time` from the user's GTK 3 settings, in milliseconds.
pub fn desktop_interval() -> Option<u32> {
    let path = xdg::config_home()?.join("gtk-3.0/settings.ini");
    let text = std::fs::read_to_string(path).ok()?;

    interval_from_ini(&text)
}

fn interval_from_ini(text: &str) -> Option<u32> {
    let sections = ini::parse(text);
    let value = ini::section(&sections, "Settings")?.get("gtk-double-click-time")?;

    value.trim().parse().ok().filter(|ms| RANGE_MS.contains(ms))
}

/// Whether a press at `now` follows one at `previous` inside `interval`.
/// Both are compositor button times in milliseconds, which wrap.
#[inline]
pub fn within(previous: u32, now: u32, interval: u32) -> bool {
    now.wrapping_sub(previous) <= interval
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_is_inclusive_and_survives_wraparound() {
        assert!(within(1000, 1500, 500));
        assert!(!within(1000, 1501, 500));
        assert!(within(u32::MAX - 100, 200, 500));
        assert!(!within(u32::MAX - 100, 500, 500));
        assert!(!within(2000, 1000, 500));
    }

    #[test]
    fn reads_only_valid_gtk_values() {
        let read = |value: &str| {
            interval_from_ini(&format!("[Settings]\ngtk-double-click-time={value}\n"))
        };

        assert_eq!(read("650"), Some(650));
        assert_eq!(read("10"), None);
        assert_eq!(read("999999"), None);
        assert_eq!(read("fast"), None);
        assert_eq!(
            interval_from_ini("[Other]\ngtk-double-click-time=650\n"),
            None
        );
    }
}
