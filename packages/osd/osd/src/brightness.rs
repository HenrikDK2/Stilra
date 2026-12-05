//! Backlight key policy. The shared device handles level conversion.
use crate::{command::Command, reading::Reading};
use stilra_backlight::{Backlight, SYSFS};
use stilra_login::RequestKind;

pub fn find() -> Option<Backlight> {
    let root = std::env::var("OSD_BACKLIGHT_ROOT").unwrap_or_else(|_| SYSFS.into());
    Backlight::builder().requested_level().discover(root)
}

pub fn apply(backlight: &mut Backlight, command: &Command) -> Reading {
    const STEP: i16 = 5;
    const MINIMUM_RAW: u32 = 1;

    let delta = if *command == Command::BrightnessUp {
        STEP
    } else {
        -STEP
    };
    let raw = backlight.step(delta, MINIMUM_RAW);
    RequestKind::Brightness {
        device: backlight.name(),
        raw,
    }
    .spawn(|result| {
        if let Err(error) = result {
            eprintln!("osd: SetBrightness failed: {error}");
        }
    });

    Reading::Brightness {
        percent: u16::from(backlight.percent()),
    }
}
