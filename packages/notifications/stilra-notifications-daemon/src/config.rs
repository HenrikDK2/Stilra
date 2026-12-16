use std::{
    io,
    path::{Path, PathBuf},
};

use stilra_config::{block_settings, read_to_string, yes_no};
use stilra_notifications::{Policy, Sticky};
use stilra_ui::Theme;
use stilra_wlclient::layer::Anchor;

pub struct Config {
    pub policy: Policy,
    pub theme: Theme,
    pub anchor: Anchor,
    pub margin: i32,
    pub width: i32,
    pub count: usize,
    pub dnd: bool,
    pub sound: bool,
    pub progress_bar: bool,
}

impl Config {
    pub fn path() -> io::Result<Option<PathBuf>> {
        let explicit = stilra_config::config_flag(
            std::env::args_os().skip(1),
            "usage: stilra-notify [--config FILE]",
        )
        .map_err(io::Error::other)?;

        Ok(explicit.or_else(stilra_config::default_path))
    }

    pub fn load(path: Option<&Path>) -> io::Result<Self> {
        let source = match path.map(read_to_string).transpose() {
            Ok(source) => source.unwrap_or_default(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };

        let mut config = Self {
            policy: Policy::default(),
            theme: stilra_config::theme::parse(&source, "notifications"),
            anchor: Anchor::Top | Anchor::Right,
            margin: 12,
            width: 320,
            count: 3,
            dnd: block_settings(&source, "panel")
                .any(|(key, value)| key == "do-not-disturb" && value == "yes"),
            sound: true,
            progress_bar: true,
        };

        for (key, value) in block_settings(&source, "notifications") {
            let value = value.trim_matches('"');
            let invalid = || io::Error::other(format!("invalid notifications setting {key}"));

            match key {
                "position" => config.anchor = anchor(value).ok_or_else(invalid)?,
                "margin" => config.margin = number(value, 0, 96).ok_or_else(invalid)?,
                "width" => config.width = number(value, 160, 640).ok_or_else(invalid)?,
                "visible-count" => config.count = number(value, 1, 6).ok_or_else(invalid)? as usize,
                "timeout-ms" | "timeout-normal" => {
                    config.policy.timeout_ms = number(value, 0, 3_600_000).ok_or_else(invalid)?
                }
                "timeout-low" => {
                    config.policy.timeout_low = number(value, 0, 3_600_000).ok_or_else(invalid)?
                }
                "timeout-critical" => {
                    config.policy.timeout_critical =
                        number(value, 0, 3_600_000).ok_or_else(invalid)?
                }
                "client-timeout" => {
                    config.policy.honor_exact = match value {
                        "clamp" => false,
                        "honor-exact" => true,
                        _ => return Err(invalid()),
                    }
                }
                "sticky" => {
                    config.policy.sticky = match value {
                        "critical" => Sticky::Critical,
                        "always" => Sticky::Always,
                        "never" => Sticky::Never,
                        _ => return Err(invalid()),
                    }
                }
                "progress-bar" => config.progress_bar = yes_no(value).ok_or_else(invalid)?,
                "sound" => config.sound = yes_no(value).ok_or_else(invalid)?,
                "do-not-disturb" => config.dnd = yes_no(value).ok_or_else(invalid)?,
                "exclude" => config.policy.exclude = identities(value),
                "mute" => config.policy.mute = identities(value),
                _ => {}
            }
        }

        config.policy.sound = config.sound && stilra_desktop::executable("paplay").is_some();
        config.policy.inline_reply = true;

        Ok(config)
    }
}

fn anchor(value: &str) -> Option<Anchor> {
    Some(match value {
        "top-left" => Anchor::Top | Anchor::Left,
        "top-center" => Anchor::Top,
        "top-right" => Anchor::Top | Anchor::Right,
        "bottom-left" => Anchor::Bottom | Anchor::Left,
        "bottom-center" => Anchor::Bottom,
        "bottom-right" => Anchor::Bottom | Anchor::Right,
        _ => return None,
    })
}

fn number(value: &str, min: i32, max: i32) -> Option<i32> {
    value.parse().ok().filter(|n| (min..=max).contains(n))
}

fn identities(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}
