//! Device classes and axis ranges, read from capability bits alone.

use super::{
    ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_X, ABS_Y, Capabilities, Device, REL_X, REL_Y,
    has_code,
};

use std::io;

// linux/input-event-codes.h buttons that tell device classes apart.
const BTN_0: usize = 0x100;
const TABLET_TOOLS: [usize; 5] = [0x140, 0x141, 0x144, 0x146, 0x147];
const BTN_TOOL_FINGER: usize = 0x145;
const BTN_TOUCH: usize = 0x14a;
const INPUT_PROP_DIRECT: usize = 1;

/// `EVIOCGABS(axis)` uses request number `0x40 + axis`.
const EVIOCGABS_NUMBER_BASE: usize = 0x40;

/// What a device is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Keyboard,
    Mouse,
    Touchpad,
    Touchscreen,
    /// Pen or mouse tool on a graphics tablet.
    Tablet,
    /// Tablet buttons and rings.
    TabletPad,
}

/// Linux KEY_* ranges. The gaps include mouse, gamepad, tablet and D-pad
/// buttons. Keep them out of the keyboard route even on composite devices.
pub const fn keyboard_code(code: u16) -> bool {
    matches!(code, 1..=0xff | 0x160..=0x1ba | 0x1bc..=0x1c3
        | 0x1d0..=0x1e5 | 0x1f1..=0x1fa | 0x200..=0x21e
        | 0x230..=0x232 | 0x240..=0x251 | 0x260..=0x289
        | 0x290..=0x2ad | 0x2b0..=0x2b5 | 0x2b8..=0x2bc)
}

/// Shared by the sysfs prefilter and the final ioctl check. Consumer and
/// macro keys can live on their own node. Do not claim a controller,
/// stylus, tablet pad, power or sensor switch just for its extra keys.
pub(crate) fn keyboard_node(keys: &[u8; super::KEY_BITMAP_BYTES]) -> bool {
    let has = |start: usize, end: usize| keys[start / 8..end / 8].iter().any(|&byte| byte != 0);

    // Retain already supported keyboard and system interfaces, even when
    // they also advertise vendor buttons (e.g. BTN_0 on a macro keyboard).
    if has(0, 0x100) {
        return true;
    }

    if has(0x100, 0x110) || has(0x120, 0x160) || has(0x220, 0x230) || has(0x2c0, 0x300) {
        return false;
    }

    (0x160..0x2c0).any(|code| {
        keyboard_code(code)
            && !matches!(code, 0x164 | 0x230..=0x232)
            && has_code(keys, usize::from(code))
    })
}

impl Capabilities {
    pub fn has_key(&self, code: usize) -> bool {
        has_code(&self.keys, code)
    }

    pub fn has_absolute(&self, code: usize) -> bool {
        has_code(&self.absolute, code)
    }

    /// Classifies the device; `None` for hardware wm does not read.
    pub fn kind(&self) -> Option<Kind> {
        let positions = self.has_absolute(ABS_X) && self.has_absolute(ABS_Y)
            || self.has_absolute(ABS_MT_POSITION_X) && self.has_absolute(ABS_MT_POSITION_Y);

        if positions && TABLET_TOOLS.iter().any(|&code| self.has_key(code)) {
            return Some(Kind::Tablet);
        }

        if positions && has_code(&self.properties, INPUT_PROP_DIRECT) {
            return Some(Kind::Touchscreen);
        }

        if positions && self.has_key(BTN_TOOL_FINGER) {
            return Some(Kind::Touchpad);
        }

        if positions && self.has_key(BTN_TOUCH) {
            return Some(Kind::Touchscreen);
        }

        // A keyboard with mouse buttons or motion also gets a pointer decoder.
        if keyboard_node(&self.keys) {
            return Some(Kind::Keyboard);
        }

        if self.has_key(BTN_0) && !self.pointer() && !self.mouse_events() {
            return Some(Kind::TabletPad);
        }

        self.mouse_events().then_some(Kind::Mouse)
    }

    /// Motion, wheel or mouse buttons can arrive on separate event nodes.
    pub fn mouse_events(&self) -> bool {
        [REL_X, REL_Y, 6, 8, 11, 12]
            .iter()
            .any(|&code| has_code(&self.relative, code))
            || (0x110..=0x117).any(|code| self.has_key(code))
    }
}

/// Range of one absolute axis.
#[derive(Debug, Clone, Copy, Default)]
pub struct AbsoluteRange {
    pub minimum: i32,
    pub maximum: i32,
    /// Units per millimetre; 0 when the driver reports none.
    pub resolution: i32,
}

/// `ABS_CNT`: number of valid evdev absolute axes (`0..0x40`).
const ABS_COUNT: usize = 0x40;

impl Device {
    /// Reads the range of absolute axis `axis` (`EVIOCGABS`).
    pub fn absolute_range(&self, axis: usize) -> io::Result<AbsoluteRange> {
        if axis >= ABS_COUNT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid evdev absolute axis",
            ));
        }

        // struct input_absinfo: value, minimum, maximum, fuzz, flat, resolution.
        let mut bytes = [0; 24];
        self.query(EVIOCGABS_NUMBER_BASE + axis, &mut bytes)?;

        let field = |index: usize| {
            let word = bytes[index * 4..index * 4 + 4]
                .try_into()
                .unwrap_or_default();

            i32::from_ne_bytes(word)
        };

        Ok(AbsoluteRange {
            minimum: field(1),
            maximum: field(2),
            resolution: field(5),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(keys: &[usize], mouse: bool) -> Option<Kind> {
        let mut caps = Capabilities {
            keys: [0; 96],
            relative: [0; 8],
            absolute: [0; 8],
            properties: [0; 4],
        };
        for code in keys {
            caps.keys[code / 8] |= 1 << (code % 8);
        }
        if mouse {
            caps.relative[0] = 3;
        }
        caps.kind()
    }

    #[test]
    fn extended_and_mixed_keyboard_nodes_keep_their_key_path() {
        assert_eq!(kind(&[30, 0x100, 0x109], false), Some(Kind::Keyboard));
        assert_eq!(kind(&[116], false), Some(Kind::Keyboard));
        assert_eq!(kind(&[142], false), Some(Kind::Keyboard));
        assert_eq!(kind(&[0x290], false), Some(Kind::Keyboard));
        assert_eq!(kind(&[0x110, 0x113, 0x290], true), Some(Kind::Keyboard));
        assert_eq!(kind(&[0x110, 0x113, 30], true), Some(Kind::Keyboard));
        assert_eq!(kind(&[0x110, 0x113], true), Some(Kind::Mouse));
    }

    #[test]
    fn controller_and_system_nodes_do_not_become_keyboards() {
        for codes in [
            &[0x164][..],
            &[0x230],
            &[0x130, 0x290],
            &[0x220, 0x247],
            &[0x2c0],
            &[0x14b],
            &[],
        ] {
            assert_eq!(kind(codes, false), None, "{codes:?}");
        }
        assert_eq!(kind(&[0x100, 0x290], false), Some(Kind::TabletPad));
    }

    #[test]
    fn out_of_bounds_codes_and_invalid_timestamps_are_safe() {
        let caps = Capabilities {
            keys: [0; 96],
            relative: [0; 8],
            absolute: [0; 8],
            properties: [0; 4],
        };
        assert!(!caps.has_key(usize::MAX));
        assert!(!caps.has_key(768));
        assert!(!caps.has_absolute(64));
        assert!(!caps.has_absolute(usize::MAX));

        let neg = super::super::InputEvent {
            seconds: -1,
            microseconds: 0,
            ..Default::default()
        };
        assert_eq!(super::super::timestamp_ns(&neg), None);
        let bad_us = super::super::InputEvent {
            seconds: 1,
            microseconds: 1_000_000,
            ..Default::default()
        };
        assert_eq!(super::super::timestamp_ns(&bad_us), None);
        let overflow = super::super::InputEvent {
            seconds: i64::MAX,
            microseconds: 0,
            ..Default::default()
        };
        assert_eq!(super::super::timestamp_ns(&overflow), None);
        let valid = super::super::InputEvent {
            seconds: 2,
            microseconds: 500,
            ..Default::default()
        };
        assert_eq!(super::super::timestamp_ns(&valid), Some(2_000_500_000));
    }
}
