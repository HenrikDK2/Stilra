use crate::{Change, Pending, System, unavailable};
use shared_dbus::{Message, Value};
use std::os::unix::fs::FileExt;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Backlight {
    root: PathBuf,
    device: String,
    maximum: u32,
    pub percent: u8,
}

fn number(path: &Path) -> io::Result<u32> {
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(io::Error::other)
}

impl Backlight {
    pub(crate) fn read(root: &Path) -> Option<Self> {
        fs::read_dir(root).ok()?.flatten().find_map(|device| {
            let root = device.path();
            let maximum = number(&root.join("max_brightness")).ok()?;
            if maximum == 0 {
                return None;
            }
            let mut light = Self {
                root,
                device: device.file_name().into_string().ok()?,
                maximum,
                percent: 0,
            };
            light.refresh().ok()?;
            Some(light)
        })
    }

    pub(crate) fn notification_file(&self) -> Option<fs::File> {
        let file = fs::File::open(self.root.join("actual_brightness")).ok()?;
        // Reading once consumes the initial kernfs notification.
        let mut bytes = [0; 32];
        file.read_at(&mut bytes, 0).ok()?;
        Some(file)
    }

    fn refresh(&mut self) -> io::Result<()> {
        let value = number(&self.root.join("actual_brightness"))
            .or_else(|_| number(&self.root.join("brightness")))?
            .min(self.maximum);
        self.percent = (u64::from(value) * 100).div_ceil(u64::from(self.maximum)) as u8;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    Unavailable,
    Unsupported,
    Percent(u8),
}

impl System {
    pub fn brightness(&self, external: bool) -> Brightness {
        if external {
            return Brightness::Unsupported;
        }
        match (&self.backlight, &self.session_path) {
            (Some(light), Some(_)) => Brightness::Percent(light.percent),
            _ => Brightness::Unavailable,
        }
    }

    pub fn refresh_brightness(&mut self) -> io::Result<()> {
        self.backlight.as_mut().ok_or_else(unavailable)?.refresh()
    }

    pub fn set_brightness(&mut self, percent: u8) -> io::Result<()> {
        let light = self.backlight.as_ref().ok_or_else(unavailable)?;
        let path = self.session_path.as_deref().ok_or_else(unavailable)?;
        let raw = ((u64::from(percent.min(100)) * u64::from(light.maximum) + 50) / 100) as u32;
        let msg = Message::call(
            self.owner(Change::Brightness)?,
            path,
            "org.freedesktop.login1.Session",
            "SetBrightness",
            vec![
                Value::String("backlight".into()),
                Value::String(light.device.clone()),
                Value::U32(raw),
            ],
        );
        self.send(Change::Brightness, msg, Pending::SetBrightness)
    }
}
