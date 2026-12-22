//! Sysfs device discovery and DRM hotplug monitoring.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Character device major of evdev nodes (linux/major.h `INPUT_MAJOR`).
pub(crate) const INPUT_MAJOR: u64 = 13;

const SYSFS_DRM: &str = "/sys/class/drm";
const SYSFS_INPUT: &str = "/sys/class/input";
const DEV_DRI: &str = "/dev/dri";
const DEV_INPUT: &str = "/dev/input";

// linux/input-event-codes.h bits in the lowest capability word.
const REL_POINTER_BITS: u64 = 0b11 | (1 << 6) | (1 << 8) | (1 << 11) | (1 << 12);
const ABS_XY_BITS: u64 = 0b11;
const ABS_MT_XY_BITS: u64 = 0b11 << 0x35;
const BTN_LEFT: usize = 0x110;

#[derive(Debug)]
pub struct Card {
    pub node: PathBuf,
    pub connectors: Vec<String>,
}

#[derive(Debug)]
pub struct Input {
    /// Keyboard or consumer keys, or the first tablet pad button.
    pub keys_or_pad: bool,
    pub relative_pointer: bool,
    /// Absolute X/Y or multitouch positions: touchpad, touchscreen or tablet.
    pub absolute: bool,
    pub node: PathBuf,
    pub name: String,
}

/// Whether `name` is `prefix` followed by one or more decimal digits.
fn numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Sorted UTF-8 entry names of directory `path`.
fn entries(path: &str) -> io::Result<Vec<String>> {
    let mut names = Vec::new();

    for entry in fs::read_dir(path)? {
        if let Ok(name) = entry?.file_name().into_string() {
            names.push(name);
        }
    }

    names.sort_unstable();

    Ok(names)
}

/// DRM cards with their connector names, such as `DP-1` for `card0-DP-1`.
pub fn cards() -> io::Result<Vec<Card>> {
    let names = match entries(SYSFS_DRM) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };

    let mut cards: Vec<_> = names
        .iter()
        .filter(|name| numbered(name, "card"))
        .map(|card| {
            // perf-ok: per-item string, count bounded by the input list
            let prefix = format!("{card}-");
            let firmware = fs::read_link(Path::new(SYSFS_DRM).join(card).join("device/driver"))
                .is_ok_and(|driver| driver.ends_with("simple-framebuffer"));
            let card = Card {
                node: Path::new(DEV_DRI).join(card),
                connectors: names
                    .iter()
                    .filter_map(|name| name.strip_prefix(&prefix).map(str::to_owned))
                    .collect(),
            };

            (firmware, card)
        })
        .collect();
    cards.sort_by_key(|(firmware, _)| *firmware);

    Ok(cards.into_iter().map(|(_, card)| card).collect())
}

/// Evdev nodes with their names and coarse capabilities. Unreadable
/// devices are logged and skipped.
pub fn inputs() -> io::Result<Vec<Input>> {
    let mut inputs = Vec::new();

    for event_name in entries(SYSFS_INPUT)?
        .into_iter()
        .filter(|name| numbered(name, "event"))
    {
        match read_input(&event_name) {
            Ok(input) => inputs.push(input),
            Err(error) => eprintln!("skipping /dev/input/{event_name}: {error}"),
        }
    }

    Ok(inputs)
}

/// The evdev nodes that report the lid of a laptop.
pub fn lid_switches() -> io::Result<Vec<PathBuf>> {
    let lid = |name: &String| {
        let path = Path::new(SYSFS_INPUT).join(name);
        let switches = fs::read_to_string(path.join("device/capabilities/sw"));
        switches.is_ok_and(|text| {
            capability_word(&text, 0).is_ok_and(|word| word & (1 << crate::evdev::SW_LID) != 0)
        })
    };

    Ok(entries(SYSFS_INPUT)?
        .into_iter()
        .filter(|name| numbered(name, "event") && lid(name))
        .map(|name| Path::new(DEV_INPUT).join(name))
        .collect())
}

/// Describe `/dev/input/<event_name>` from its sysfs attributes.
fn read_input(event_name: &str) -> io::Result<Input> {
    let device = Path::new(SYSFS_INPUT).join(event_name).join("device");
    let name = fs::read_to_string(device.join("name"))?;

    let capabilities = device.join("capabilities");
    let keys = fs::read_to_string(capabilities.join("key"))?;
    let relative = capability_word(&fs::read_to_string(capabilities.join("rel"))?, 0)?;
    let absolute = capability_word(&fs::read_to_string(capabilities.join("abs"))?, 0)?;
    let buttons = capability_word(&keys, BTN_LEFT / 64)? >> (BTN_LEFT % 64);
    let keys_or_pad = keyboard_or_pad(&keys)?;

    Ok(Input {
        keys_or_pad,
        relative_pointer: relative & REL_POINTER_BITS != 0 || buttons & 0xff != 0,
        absolute: absolute & ABS_XY_BITS == ABS_XY_BITS
            || absolute & ABS_MT_XY_BITS == ABS_MT_XY_BITS,
        node: Path::new(DEV_INPUT).join(event_name),
        name: name.trim_end().into(),
    })
}

fn keyboard_or_pad(keys: &str) -> io::Result<bool> {
    let mut bits = [0; crate::evdev::KEY_COUNT / 8];
    for (bytes, word) in bits
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(keys.split_whitespace().rev())
    {
        let word = u64::from_str_radix(word, 16).map_err(io::Error::other)?;
        *bytes = word.to_le_bytes();
    }

    Ok(bits[0x100 / 8] & 1 != 0 || crate::evdev::keyboard_node(&bits))
}

/// Sysfs lists 64-bit capability words from the highest to the lowest.
fn capability_word(text: &str, index: usize) -> io::Result<u64> {
    let word = text.split_whitespace().rev().nth(index).unwrap_or("0");
    u64::from_str_radix(word, 16).map_err(io::Error::other)
}

/// Major number of a `dev_t`, as glibc `gnu_dev_major` decodes it.
fn device_major(device: u64) -> u64 {
    ((device >> 8) & 0xfff) | ((device >> 32) & 0xffff_f000)
}

/// Fail unless `file` is a character device with major number `major`.
pub(crate) fn check_node(file: &fs::File, major: u64) -> io::Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};

    let metadata = file.metadata()?;

    if metadata.file_type().is_char_device() && device_major(metadata.rdev()) == major {
        Ok(())
    } else {
        Err(io::Error::other("unexpected device type"))
    }
}

mod monitor;
pub use monitor::{DrmMonitor, PowerSupplyMonitor};
pub mod vt;

#[cfg(test)]
mod tests {
    use super::keyboard_or_pad;

    #[test]
    fn sysfs_words_preserve_macro_but_not_dpad_nodes() {
        // KEY_MACRO1 is word 10 bit 16. BTN_DPAD_UP is word 8 bit 32.
        assert!(keyboard_or_pad("10000 0 0 0 0 0 0 0 0 0 0\n").unwrap());
        assert!(!keyboard_or_pad("10000 0 100000000 0 0 0 0 0 0 0 0").unwrap());
        assert!(keyboard_or_pad("1 0 0 0 0").unwrap());
        assert!(keyboard_or_pad("40000000").unwrap());
        assert!(!keyboard_or_pad("0").unwrap());
        assert!(keyboard_or_pad("invalid").is_err());
    }
}
