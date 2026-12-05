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

        if self.has_key(BTN_0) && !self.keyboard() && !self.pointer() {
            return Some(Kind::TabletPad);
        }

        if self.keyboard() {
            return Some(Kind::Keyboard);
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

impl Device {
    /// Reads the range of absolute axis `axis` (`EVIOCGABS`).
    pub fn absolute_range(&self, axis: usize) -> io::Result<AbsoluteRange> {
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
