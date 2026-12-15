use crate::motion::MotionPreference;
use std::{fs, time::Duration};

pub fn enabled() -> bool {
    duration(Duration::from_nanos(1_000_000_000)) != 0
}

pub fn duration(base: Duration) -> u64 {
    if stilra_sys::test_var!("WM_TEST_ANIMATIONS").is_some_and(|value| value == "off") {
        return 0;
    }

    let system = fs::read_to_string("/etc/stilra/config").unwrap_or_default();
    let defaults = std::env::var_os("STILRA_DEFAULT_CONFIG")
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    system_duration(base, &defaults, &system)
}

// Greeter preferences come only from the packaged defaults and system file.
// Keep their precedence separate from the logged-in session's source selection.
fn system_duration(base: Duration, defaults: &str, system: &str) -> u64 {
    MotionPreference::from_sources([defaults, system]).scaled_ns(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_disabled_spellings_override_enabled_defaults() {
        let base = Duration::from_millis(220);
        for disabled in ["animations = off", "animations {\n enabled = no\n}"] {
            assert_eq!(system_duration(base, "animations = on", disabled), 0);
            assert_eq!(system_duration(base, disabled, ""), 0);
        }
    }

    #[test]
    fn later_system_preference_reenables_with_default_speed_and_submillisecond_precision() {
        let defaults = "animations {\n enabled = no\n speed = 2\n}";
        let base = Duration::from_micros(500);
        let expected = if stilra_sys::test_var!("WM_TEST_ANIMATIONS").is_some_and(|v| v == "off") {
            0
        } else {
            250_000
        };
        assert_eq!(system_duration(base, defaults, "animations = on"), expected);
    }
}
