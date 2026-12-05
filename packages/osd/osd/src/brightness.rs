//! Backlight level from sysfs; changes go through logind `SetBrightness`.

use crate::{command::Command, reading::Reading};
use std::{fs, path::Path};
use stilra_login::RequestKind;

/// Directory scanned for backlight devices.
const DEFAULT_ROOT: &str = "/sys/class/backlight";

/// Environment variable that replaces `DEFAULT_ROOT` (tests).
const ROOT_VARIABLE: &str = "OSD_BACKLIGHT_ROOT";

/// Percent per brightness key press.
const STEP: i64 = 5;

/// Lowest raw level a key press reaches, so the screen never goes black.
const MINIMUM_RAW: i64 = 1;

/// The first backlight device with a range.
pub struct Backlight {
    /// Sysfs device name, passed to logind.
    device: String,
    maximum: i64,
    current: i64,
}

fn number(path: &Path) -> Option<i64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

impl Backlight {
    pub fn find() -> Option<Self> {
        let root = std::env::var(ROOT_VARIABLE).unwrap_or_else(|_| DEFAULT_ROOT.into());
        let mut entries: Vec<_> = fs::read_dir(root).ok()?.flatten().collect();
        entries.sort_by_key(fs::DirEntry::file_name);

        entries.iter().find_map(|entry| {
            let directory = entry.path();
            let maximum = number(&directory.join("max_brightness")).filter(|&max| max > 0)?;
            let current = number(&directory.join("brightness"))?;

            Some(Self {
                device: entry.file_name().into_string().ok()?,
                maximum,
                current,
            })
        })
    }

    fn percent(&self, raw: i64) -> u16 {
        ((raw * 100 + self.maximum / 2) / self.maximum).clamp(0, 100) as u16
    }

    /// Moves one step, asks logind for the new level and returns what to show.
    pub fn apply(&mut self, command: &Command) -> Reading {
        let direction = if *command == Command::BrightnessUp {
            1
        } else {
            -1
        };
        let target = (i64::from(self.percent(self.current)) + direction * STEP).clamp(0, 100);
        let raw = (target * self.maximum / 100)
            .max(MINIMUM_RAW)
            .min(self.maximum);

        self.current = raw;
        RequestKind::Brightness {
            device: &self.device,
            raw: raw as u32,
        }
        .spawn(|result| {
            if let Err(error) = result {
                eprintln!("osd: SetBrightness failed: {error}");
            }
        });

        Reading::Brightness {
            percent: self.percent(raw),
        }
    }
}
