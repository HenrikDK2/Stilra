//! Shortcut parsing and declarative defaults for Wayland app models.

use crate::wl::KeyEvent;

/// A normalized keysym and its active shortcut modifiers.
///
/// ```
/// use stilra_app::keymap::{Binding, CTRL};
/// assert_eq!(Binding::parse("Ctrl+A").map(Binding::parts), Some((CTRL, 97)));
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    sym: u32,
    mods: u8,
}

pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const SUPER: u8 = 8;

pub const BACKSPACE: u32 = 0xff08;
pub const TAB: u32 = 0xff09;
pub const ENTER: u32 = 0xff0d;
pub const ESC: u32 = 0xff1b;
pub const HOME: u32 = 0xff50;
pub const LEFT: u32 = 0xff51;
pub const UP: u32 = 0xff52;
pub const RIGHT: u32 = 0xff53;
pub const DOWN: u32 = 0xff54;
pub const PAGE_UP: u32 = 0xff55;
pub const PAGE_DOWN: u32 = 0xff56;
pub const END: u32 = 0xff57;
pub const F5: u32 = 0xffc2;
pub const F6: u32 = 0xffc3;
pub const F2: u32 = 0xffbf;
pub const DELETE: u32 = 0xffff;
pub const CTRL_SHIFT: u8 = CTRL | SHIFT;

impl Binding {
    pub fn parse(name: &str) -> Option<Self> {
        let mut mods = 0;
        let mut parts = name.split('+').peekable();

        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return Some(Self {
                    sym: symbol(part)?,
                    mods,
                });
            }

            mods |= match part {
                "Ctrl" => CTRL,
                "Alt" => ALT,
                "Shift" => SHIFT,
                "Super" => SUPER,
                _ => return None,
            };
        }

        None
    }

    pub fn event(event: KeyEvent) -> Self {
        let mods = (u8::from(event.mods.ctrl()) * CTRL)
            | (u8::from(event.mods.alt()) * ALT)
            | (u8::from(event.mods.shift()) * SHIFT)
            | (u8::from(event.mods.logo()) * SUPER);
        let sym = match event.sym {
            65..=90 => event.sym + 32,
            0xfe20 => TAB,
            value => value,
        };

        Self { sym, mods }
    }

    pub fn parts(self) -> (u8, u32) {
        (self.mods, self.sym)
    }

    /// The last override wins. An explicit empty action disables the binding.
    pub fn resolve<A: Copy>(
        self,
        overrides: &[(Self, Option<A>)],
        default: impl FnOnce(Self) -> Option<A>,
    ) -> Option<A> {
        overrides
            .iter()
            .rev()
            .find(|(custom, _)| *custom == self)
            .map_or_else(|| default(self), |&(_, action)| action)
    }
}

fn symbol(name: &str) -> Option<u32> {
    Some(match name {
        "Backspace" => BACKSPACE,
        "Tab" => TAB,
        "Enter" => ENTER,
        "Esc" => ESC,
        "Home" => HOME,
        "Left" => LEFT,
        "Up" => UP,
        "Right" => RIGHT,
        "Down" => DOWN,
        "PageUp" => PAGE_UP,
        "PageDown" => PAGE_DOWN,
        "End" => END,
        "Delete" | "Del" => DELETE,
        "plus" => u32::from(b'+'),
        "minus" => u32::from(b'-'),
        value if value.starts_with('F') && value.len() > 1 => {
            let function = value[1..].parse::<u32>().ok()?;

            if !(1..=35).contains(&function) {
                return None;
            }

            0xffbd + function
        }
        single if single.len() == 1 => u32::from(single.as_bytes()[0].to_ascii_lowercase()),
        _ => return None,
    })
}

/// Declare action names and default chords in one table. Defaults compile to a match.
///
/// ```
/// # use stilra_app::keymap::{Binding, CTRL};
/// #[derive(PartialEq)]
/// enum Action { Copy, Retry }
/// stilra_app::app_keymap! {
///     Action {
///         Copy: "copy", [(CTRL, 99)],
///         Retry: "retry", [],
///     }
/// }
/// assert!(Action::default_binding(Binding::parse("Ctrl+C").unwrap()) == Some(Action::Copy));
/// assert!(Action::from_name("retry") == Some(Action::Retry));
/// ```
#[macro_export]
macro_rules! app_keymap {
    ($action:ident { $($variant:ident: $name:literal, [$($chord:pat),*]),* $(,)? }) => {
        impl $action {
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    _ => None,
                }
            }

            pub fn default_binding(binding: $crate::keymap::Binding) -> Option<Self> {
                match binding.parts() {
                    $($($chord => Some(Self::$variant),)*)*
                    _ => None,
                }
            }
        }
    };
}
