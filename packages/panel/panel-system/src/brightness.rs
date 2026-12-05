use crate::{Change, Pending, System, unavailable};
use std::os::unix::fs::FileExt;
use std::{fs, io, path::Path};
use stilra_dbus::{Message, Value};

/// Sysfs backlight device, read through one long-lived file handle.
#[derive(Debug)]
pub struct Backlight {
    /// `actual_brightness` when present, else `brightness`.
    value: fs::File,
    /// True when `value` is `actual_brightness`, which signals changes
    /// through priority epoll events.
    pub(crate) has_notifications: bool,
    /// Sysfs device name, passed to logind when setting brightness.
    device: String,
    maximum: u32,
    /// Current brightness, rounded up to a whole percent.
    pub percent: u8,
}

const READ_BUFFER_LEN: usize = 32;
const LOGIND_SESSION: &str = "org.freedesktop.login1.Session";
const BACKLIGHT_SUBSYSTEM: &str = "backlight";

fn number(path: &Path) -> io::Result<u32> {
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(io::Error::other)
}

impl Backlight {
    pub(crate) fn read(root: &Path) -> Option<Self> {
        fs::read_dir(root)
            .ok()?
            .flatten()
            .find_map(|entry| Self::open_device(&entry))
    }

    /// Open one sysfs device directory, skipping devices without a range.
    fn open_device(entry: &fs::DirEntry) -> Option<Self> {
        let device_dir = entry.path();
        let maximum = number(&device_dir.join("max_brightness")).ok()?;

        if maximum == 0 {
            return None;
        }

        let actual = fs::File::open(device_dir.join("actual_brightness"));
        let has_notifications = actual.is_ok();
        let value = actual
            .or_else(|_| fs::File::open(device_dir.join("brightness")))
            .ok()?;
        let mut light = Self {
            value,
            has_notifications,
            device: entry.file_name().into_string().ok()?,
            maximum,
            percent: 0,
        };

        light.refresh().ok()?;

        Some(light)
    }

    pub(crate) fn notification_fd(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        use std::os::fd::AsFd;
        self.has_notifications.then(|| self.value.as_fd())
    }

    fn refresh(&mut self) -> io::Result<()> {
        let mut bytes = [0; READ_BUFFER_LEN];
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

/// Brightness state shown for one output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brightness {
    /// No backlight or no logind session yet.
    Unavailable,
    /// This system service controls hardware backlights only.
    Unsupported,
    Percent(u8),
}

impl System {
    /// Whether a usable hardware backlight was found, independent of logind.
    pub fn has_backlight(&self) -> bool {
        self.backlight.is_some()
    }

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
        let percent = u64::from(percent.min(100));
        let raw = ((percent * u64::from(light.maximum) + 50) / 100) as u32;
        let msg = Message::call(
            self.owner(Change::Brightness)?,
            path,
            LOGIND_SESSION,
            "SetBrightness",
            vec![
                Value::String(BACKLIGHT_SUBSYSTEM.into()),
                Value::String(light.device.clone()),
                Value::U32(raw),
            ],
        );

        self.send(Change::Brightness, msg, Pending::SetBrightness)
    }
}
