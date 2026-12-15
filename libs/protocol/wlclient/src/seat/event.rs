//! High-level pointer and keyboard events delivered to a [`SeatHandler`](super::SeatHandler).

/// Linux evdev code of the primary mouse button.
pub const BUTTON_LEFT: u32 = 0x110;

/// Linux evdev code of the secondary mouse button.
pub const BUTTON_RIGHT: u32 = 0x111;

/// Linux evdev code of the middle mouse button.
pub const BUTTON_MIDDLE: u32 = 0x112;

/// A pointer event on the surface that holds pointer focus.
///
/// Positions are surface-local logical pixels.
///
/// ```text
/// use stilra_wlclient::{BUTTON_LEFT, PointerEvent};
///
/// fn is_left_click(event: PointerEvent) -> bool {
///     matches!(event, PointerEvent::Button { button: BUTTON_LEFT, pressed: true, .. })
/// }
///
/// assert!(is_left_click(PointerEvent::Button {
///     button: BUTTON_LEFT,
///     pressed: true,
///     x: 4.0,
///     y: 8.0,
/// }));
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    /// The pointer entered the surface.
    Enter { x: f64, y: f64 },

    /// The pointer moved over the surface.
    Move { x: f64, y: f64 },

    /// The pointer left the surface, or its device went away.
    /// Delivered while [`Seat::pointer_focus`](super::Seat::pointer_focus) is still set.
    Leave,

    /// A button changed state at the last known position.
    Button {
        button: u32,
        pressed: bool,
        x: f64,
        y: f64,
    },

    /// One `wl_pointer.frame` of scrolling, positive down and right. Feed it to
    /// `stilra_ui::scroll::Scroller` instead of interpreting the fields.
    Scroll {
        /// Logical pixels.
        vertical: f64,
        horizontal: f64,
        source: ScrollSource,
        /// Wheel travel in detents (`axis_value120 / 120`, or `axis_discrete`); zero when the
        /// compositor sent none.
        notches: (f64, f64),
        /// `axis_stop` was sent for the (horizontal, vertical) axis: fingers left the pad.
        stop: (bool, bool),
        /// Compositor timestamp of the last axis event, milliseconds.
        time: u32,
        /// Modifiers held when the frame arrived, for Ctrl+wheel zoom.
        mods: KeyMods,
    },

    /// A touchpad pinch (`zwp_pointer_gesture_pinch_v1`) at the pointer position.
    Pinch {
        phase: PinchPhase,
        /// Spread relative to the start of the gesture: 1 at `Begin`, above 1 zooms in.
        scale: f64,
        x: f64,
        y: f64,
    },
}

/// Where a pinch gesture is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinchPhase {
    Begin,
    Update,
    End,
    /// The gesture was cancelled; undo what it did.
    Cancel,
}

/// Origin of a scroll frame (`wl_pointer.axis_source`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollSource {
    /// The compositor did not say; treat like a wheel when notches arrive, else like fingers.
    #[default]
    Unknown,
    Wheel,
    WheelTilt,
    /// Touchpad or touch: pixel-exact, ends with `stop`.
    Finger,
    /// Trackpoint button scrolling and similar.
    Continuous,
}

impl PointerEvent {
    /// Logical position supplied by a hit-testable pointer event.
    pub fn position(self) -> Option<(f64, f64)> {
        match self {
            Self::Enter { x, y }
            | Self::Move { x, y }
            | Self::Button { x, y, .. }
            | Self::Pinch { x, y, .. } => Some((x, y)),
            Self::Leave | Self::Scroll { .. } => None,
        }
    }
}

/// A key press after keymap lookup.
///
/// Without a usable keymap `sym` is 0 and `text` is `None`; `key` still
/// identifies the physical key.
///
/// ```text
/// use stilra_wlclient::{KeyEvent, KeyMods};
///
/// fn is_ctrl_shortcut(event: &KeyEvent, letter: char) -> bool {
///     event.mods.ctrl() && event.text.is_some_and(|text| text.eq_ignore_ascii_case(&letter))
/// }
///
/// let event = KeyEvent {
///     key: 46,
///     sym: 0x63,
///     text: Some('c'),
///     mods: KeyMods::CTRL,
///     repeated: false,
/// };
///
/// assert!(is_ctrl_shortcut(&event, 'c'));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// Linux evdev keycode, as in `wl_keyboard.key`.
    pub key: u32,

    /// XKB keysym; compare with `stilra_keymap::keysyms`.
    pub sym: u32,

    /// Character the key types, if any.
    pub text: Option<char>,

    /// Modifiers in effect for this press.
    pub mods: KeyMods,

    /// True for events synthesized by key repeat.
    pub repeated: bool,
}

/// The modifiers held during a key press.
///
/// ```text
/// use stilra_wlclient::KeyMods;
///
/// let mods = KeyMods::CTRL.with(KeyMods::SHIFT);
///
/// assert!(mods.ctrl() && mods.shift());
/// assert!(!mods.alt() && !mods.logo());
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyMods(u8);

impl KeyMods {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1);
    pub const CTRL: Self = Self(2);
    pub const ALT: Self = Self(4);

    /// Super / Windows key.
    pub const LOGO: Self = Self(8);

    /// Caps Lock is on (locked modifier).
    pub const CAPS: Self = Self(16);

    /// Both sets together.
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Without the lock state: the flags a shortcut compares.
    pub const fn held(self) -> Self {
        Self(self.0 & !Self::CAPS.0)
    }

    pub const fn shift(self) -> bool {
        self.0 & Self::SHIFT.0 != 0
    }

    /// Backward focus traversal for either XKB spelling of Shift+Tab.
    pub const fn reverse_tab(self, sym: u32) -> bool {
        use stilra_keymap::keysyms::{ISO_LEFT_TAB, TAB};
        sym == ISO_LEFT_TAB || (sym == TAB && self.shift())
    }

    pub const fn ctrl(self) -> bool {
        self.0 & Self::CTRL.0 != 0
    }

    pub const fn alt(self) -> bool {
        self.0 & Self::ALT.0 != 0
    }

    pub const fn logo(self) -> bool {
        self.0 & Self::LOGO.0 != 0
    }

    pub const fn caps(self) -> bool {
        self.0 & Self::CAPS.0 != 0
    }
}

#[test]
fn reverse_tab_respects_both_keymap_forms() {
    use stilra_keymap::keysyms::{DOWN, ISO_LEFT_TAB, TAB};

    assert!(!KeyMods::NONE.reverse_tab(TAB));
    assert!(KeyMods::SHIFT.reverse_tab(TAB));
    assert!(KeyMods::NONE.reverse_tab(ISO_LEFT_TAB));
    assert!(KeyMods::SHIFT.with(KeyMods::CTRL).reverse_tab(ISO_LEFT_TAB));
    assert!(!KeyMods::SHIFT.reverse_tab(DOWN));
}
