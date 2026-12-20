//! Sysfs backlight discovery, cached readings, and level conversion.
#![forbid(unsafe_code)]

use std::{
    fs, io,
    os::fd::{AsFd, BorrowedFd},
    os::unix::fs::FileExt,
    path::Path,
};

/// Default Linux backlight class directory.
pub const SYSFS: &str = "/sys/class/backlight";
const READ_BUFFER_LEN: usize = 32;

/// A backlight device with an open brightness file.
///
/// ```no_run
/// if let Some(light) = stilra_backlight::Backlight::discover(stilra_backlight::SYSFS) {
///     println!("{} is at {}%", light.name(), light.percent());
/// }
/// ```
#[derive(Debug)]
pub struct Backlight {
    value: fs::File,
    has_notifications: bool,
    name: String,
    maximum: u32,
    current: u32,
    submitted: Option<u32>,
}

/// Choose the sysfs reading and device order before discovering a backlight.
///
/// ```no_run
/// let light = stilra_backlight::Backlight::builder()
///     .requested_level()
///     .discover(stilra_backlight::SYSFS);
/// ```
#[derive(Default)]
pub struct Builder {
    directory_order: bool,
    requested_level: bool,
}

impl Builder {
    /// Keep filesystem enumeration order when multiple devices are available.
    pub fn directory_order(mut self) -> Self {
        self.directory_order = true;
        self
    }

    /// Read the requested brightness even when an actual-brightness file exists.
    pub fn requested_level(mut self) -> Self {
        self.requested_level = true;
        self
    }

    pub fn discover(self, root: impl AsRef<Path>) -> Option<Backlight> {
        let mut entries = fs::read_dir(root).ok()?.flatten();

        if self.directory_order {
            return entries.find_map(|entry| Backlight::open(&entry, self.requested_level));
        }

        let mut entries: Vec<_> = entries.collect();
        entries.sort_by_key(fs::DirEntry::file_name);

        entries
            .iter()
            .find_map(|entry| Backlight::open(entry, self.requested_level))
    }
}

impl Backlight {
    pub fn builder() -> Builder {
        Builder::default()
    }

    /// Find a device by name order, preferring actual brightness when available.
    pub fn discover(root: impl AsRef<Path>) -> Option<Self> {
        Self::builder().discover(root)
    }

    fn open(entry: &fs::DirEntry, requested_level: bool) -> Option<Self> {
        let path = entry.path();
        let maximum = fs::read_to_string(path.join("max_brightness"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        if maximum == 0 {
            return None;
        }

        let (value, has_notifications) = if requested_level {
            (fs::File::open(path.join("brightness")).ok()?, false)
        } else if let Ok(actual) = fs::File::open(path.join("actual_brightness")) {
            (actual, true)
        } else {
            (fs::File::open(path.join("brightness")).ok()?, false)
        };
        let mut light = Self {
            value,
            has_notifications,
            name: entry.file_name().into_string().ok()?,
            maximum,
            current: 0,
            submitted: None,
        };

        light.refresh().ok()?;

        Some(light)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn notification_fd(&self) -> Option<BorrowedFd<'_>> {
        self.has_notifications.then(|| self.value.as_fd())
    }

    pub fn refresh(&mut self) -> io::Result<()> {
        let mut bytes = [0; READ_BUFFER_LEN];
        let count = self.value.read_at(&mut bytes, 0)?;
        let text = std::str::from_utf8(&bytes[..count]).map_err(io::Error::other)?;
        self.current = text
            .trim()
            .parse::<u32>()
            .map_err(io::Error::other)?
            .min(self.maximum);

        Ok(())
    }

    pub fn percent(&self) -> u8 {
        let maximum = u64::from(self.maximum);
        ((u64::from(self.current) * 100 + maximum / 2) / maximum) as u8
    }

    pub fn percent_ceil(&self) -> u8 {
        (u64::from(self.current) * 100).div_ceil(u64::from(self.maximum)) as u8
    }

    pub fn raw_for_percent(&self, percent: u8) -> u32 {
        let percent = u64::from(percent.min(100));
        ((percent * u64::from(self.maximum) + 50) / 100) as u32
    }

    /// Record a successfully submitted write without changing the observed reading.
    pub fn submitted(&mut self, raw: u32) {
        self.submitted = Some(raw.min(self.maximum));
    }

    /// Return to hardware readings after the last pending write completes.
    pub fn reconciled(&mut self) {
        self.submitted = None;
    }

    /// Calculate the next target without publishing it as a hardware reading.
    pub fn next_level(&mut self, percent: i16) -> u32 {
        let observed = self.current;
        self.current = self.submitted.unwrap_or(observed);
        let raw = self.step(percent, 0);
        self.current = observed;
        raw
    }

    /// Advance the cached reading by percent. Return the raw level for a write.
    pub fn step(&mut self, percent: i16, minimum_raw: u32) -> u32 {
        let target = i64::from(self.percent()) + i64::from(percent);
        let level = (target.clamp(0, 100) * i64::from(self.maximum) / 100) as u32;
        // On coarse displays one raw level can exceed the requested step.
        // Never let rounding leave a key press stuck between the limits.
        let level = match percent {
            1.. => level.max(self.current.saturating_add(1)),
            ..0 => level.min(self.current.saturating_sub(1)),
            0 => self.current,
        };
        self.current = level.max(minimum_raw).min(self.maximum);

        self.current
    }
}

#[test]
fn five_percent_keys_reach_both_limits_on_coarse_backlights() {
    use stilra_test::Sandbox;

    let sandbox = Sandbox::new("backlight-steps");
    let root = sandbox.path();
    let device = sandbox.create_dir("panel");
    fs::write(device.join("brightness"), "1\n").unwrap();

    for maximum in [7, 10, 15, 20] {
        fs::write(device.join("max_brightness"), maximum.to_string()).unwrap();
        let mut light = Backlight::builder()
            .requested_level()
            .discover(root)
            .unwrap();
        for level in 2..=maximum {
            assert_eq!(light.step(5, 1), level);
        }
        assert_eq!(light.step(5, 1), maximum);
        for level in (1..maximum).rev() {
            assert_eq!(light.step(-5, 1), level);
        }
        assert_eq!(light.step(-5, 1), 1);
    }
}
