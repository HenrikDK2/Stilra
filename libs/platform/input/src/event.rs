//! Raw evdev records in, device-independent events out.

/// One `struct input_event`: microsecond timestamp, type, code, value.
#[derive(Debug, Clone, Copy, Default)]
pub struct Raw {
    pub time_us: u64,
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

/// What a device did, in pixels and Linux button codes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Absolute pointer position normalized to the output.
    AbsoluteMotion {
        x: f64,
        y: f64,
    },
    /// Relative pointer motion after acceleration.
    Motion {
        dx: f64,
        dy: f64,
        unaccelerated: (f64, f64),
    },
    Button {
        code: u16,
        down: bool,
    },
    /// Finger scrolling in pixels, natural-scroll direction applied.
    Scroll {
        dx: f64,
        dy: f64,
    },
    /// Wheel detents scrolled, in pixels, natural-scroll direction applied.
    Wheel {
        dx: f64,
        dy: f64,
    },
    /// The fingers stopped scrolling.
    ScrollEnd,
    SwipeBegin {
        fingers: u32,
    },
    SwipeUpdate {
        dx: f64,
        dy: f64,
    },
    SwipeEnd {
        cancelled: bool,
    },
    PinchBegin {
        fingers: u32,
    },
    /// `scale` is relative to the start, `rotation` in degrees clockwise since the last update.
    PinchUpdate {
        dx: f64,
        dy: f64,
        scale: f64,
        rotation: f64,
    },
    PinchEnd {
        cancelled: bool,
    },
    HoldBegin {
        fingers: u32,
    },
    HoldEnd {
        cancelled: bool,
    },
    /// A touchscreen contact began; `x` and `y` are 0..1 across the screen.
    TouchDown {
        slot: u32,
        x: f64,
        y: f64,
    },
    TouchMotion {
        slot: u32,
        x: f64,
        y: f64,
    },
    TouchUp {
        slot: u32,
    },
    /// End of one device report: clients apply the touch changes together.
    TouchFrame,
    TouchCancel,
    Tablet(crate::tablet::TabletFrame),
    TabletPadMotion(crate::tablet::PadMotion),
    TabletPadButton {
        button: u32,
        down: bool,
    },
    Key {
        code: u16,
        down: bool,
    },
}
