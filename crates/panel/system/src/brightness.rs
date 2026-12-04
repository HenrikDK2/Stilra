use crate::{Change, Pending, System, unavailable};
use shared_dbus::{Message, Value};
use std::os::unix::fs::FileExt;
use std::{fs, io, path::Path};

#[derive(Debug)]
pub struct Backlight {
    value: fs::File,
    pub(crate) has_notifications: bool,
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
            let actual = fs::File::open(root.join("actual_brightness"));
            let has_notifications = actual.is_ok();
            let value = actual
                .or_else(|_| fs::File::open(root.join("brightness")))
                .ok()?;
            let mut light = Self {
                value,
                has_notifications,
                device: device.file_name().into_string().ok()?,
                maximum,
                percent: 0,
            };
            light.refresh().ok()?;
            Some(light)
        })
    }

    pub(crate) fn notification_fd(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        use std::os::fd::AsFd;
        self.has_notifications.then(|| self.value.as_fd())
    }

    fn refresh(&mut self) -> io::Result<()> {
        let mut bytes = [0; 32];
        let count = self.value.read_at(&mut bytes, 0)?;
        let text = std::str::from_utf8(&bytes[..count]).map_err(io::Error::other)?;
        let value = text
            .trim()
            .parse::<u32>()
            .map_err(io::Error::other)?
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
