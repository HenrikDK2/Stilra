use std::{fs, time::Duration};

pub(crate) fn enabled() -> bool {
    duration(Duration::from_nanos(1_000_000_000)) != 0
}

pub(crate) fn duration(base: Duration) -> u64 {
    if std::env::var_os("WM_TEST_ANIMATIONS").is_some_and(|value| value == "off") {
        return 0;
    }

    let system = fs::read_to_string("/etc/stilra/config").unwrap_or_default();
    let defaults = std::env::var_os("STILRA_DEFAULT_CONFIG")
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();
    let mut enabled = true;
    let mut speed = 1.0;

    for (key, value) in stilra_config::block_settings(&defaults, "animations")
        .chain(stilra_config::block_settings(&system, "animations"))
    {
        match (key, value) {
            ("enabled", "no") => enabled = false,
            ("enabled", "yes") => enabled = true,
            ("speed", value) => {
                if let Ok(multiplier) = value.parse::<f32>()
                    && (0.1..=10.0).contains(&multiplier)
                {
                    speed = multiplier;
                }
            }
            _ => {}
        }
    }

    if enabled {
        base.div_f32(speed).as_nanos() as u64
    } else {
        0
    }
}
