//! Backlight key policy. The shared device handles level conversion.
use crate::{command::Command, reading::Reading};
use stilra_backlight::{Backlight, SYSFS};
use stilra_login::RequestKind;

#[derive(Default)]
pub struct Brightness(Option<Backlight>);

impl Brightness {
    pub fn change(&mut self, command: &Command) -> Option<Reading> {
        if self.0.is_none() {
            self.0 = find();
        }

        let Some(backlight) = &mut self.0 else {
            stilra_log::warn!("app", "osd: no backlight device");
            return None;
        };

        Some(apply(backlight, command))
    }
}

fn find() -> Option<Backlight> {
    let root = stilra_sys::test_string!("OSD_BACKLIGHT_ROOT").unwrap_or_else(|| SYSFS.into());
    Backlight::builder().requested_level().discover(root)
}

fn apply(backlight: &mut Backlight, command: &Command) -> Reading {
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
            stilra_log::warn!("app", "osd: SetBrightness failed: {error}");
        }
    });

    Reading::Brightness {
        percent: u16::from(backlight.percent()),
    }
}
