//! Shortcut parsing and declarative defaults for Wayland app models.

use std::fmt::Write;

use crate::wl::{KeyEvent, KeyMods};

/// A normalized keysym and its active shortcut modifiers.
///
/// ```text
/// use stilra_app::keymap::{Binding, CTRL};
/// assert_eq!(Binding::parse("Ctrl+A").map(Binding::parts), Some((CTRL, 97)));
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    sym: u32,
    mods: KeyMods,
}

pub const NONE: KeyMods = KeyMods::NONE;
pub const CTRL: KeyMods = KeyMods::CTRL;
pub const ALT: KeyMods = KeyMods::ALT;
pub const SHIFT: KeyMods = KeyMods::SHIFT;
pub const SUPER: KeyMods = KeyMods::LOGO;

pub use crate::wl::keysyms::{
    BACKSPACE, DELETE, DOWN, END, ESCAPE as ESC, HOME, ISO_LEFT_TAB, LEFT, PAGE_DOWN, PAGE_UP,
    RETURN as ENTER, RIGHT, TAB, UP,
};
pub const F2: u32 = crate::wl::keysyms::F1 + 1;
pub const F5: u32 = crate::wl::keysyms::F1 + 4;
pub const F6: u32 = crate::wl::keysyms::F1 + 5;
pub const CTRL_SHIFT: KeyMods = CTRL.with(SHIFT);

impl Binding {
    pub fn parse(name: &str) -> Option<Self> {
        let mut mods = NONE;
        let mut parts = name.split('+').peekable();

        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return Some(Self {
                    sym: symbol(part)?,
                    mods,
                });
            }

            mods = mods.with(match part {
                "Ctrl" => CTRL,
                "Alt" => ALT,
                "Shift" => SHIFT,
                "Super" => SUPER,
                _ => return None,
            });
        }

        None
    }

    pub fn event(event: KeyEvent) -> Self {
        let mut mods = event.mods.held();

        let sym = match event.sym {
            65..=90 => event.sym + 32,
            ISO_LEFT_TAB => {
                mods = mods.with(SHIFT);
                TAB
            }
            value => value,
        };

        Self { sym, mods }
    }

    pub fn parts(self) -> (KeyMods, u32) {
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

const NAMED: &[(&str, u32)] = &[
    ("Backspace", BACKSPACE),
    ("Tab", TAB),
    ("Enter", ENTER),
    ("Esc", ESC),
    ("Home", HOME),
    ("Left", LEFT),
    ("Up", UP),
    ("Right", RIGHT),
    ("Down", DOWN),
    ("PageUp", PAGE_UP),
    ("PageDown", PAGE_DOWN),
    ("End", END),
    ("Delete", DELETE),
    ("Del", DELETE),
    ("plus", 43),
    ("minus", 45),
];

impl Binding {
    /// Prefer the newest effective override, then the first unshadowed default.
    /// The same resolver drives keyboard input and menu hints.
    pub fn preferred<A: Copy + Eq>(
        action: A,
        overrides: &[(Self, Option<A>)],
        defaults: &[(KeyMods, &[u32])],
        resolve_default: impl Fn(Self) -> Option<A>,
    ) -> Option<Self> {
        let custom = overrides
            .iter()
            .rev()
            .filter_map(|&(binding, target)| (target == Some(action)).then_some(binding));
        let built_in = defaults
            .iter()
            .flat_map(|&(mods, symbols)| symbols.iter().map(move |&sym| Self { mods, sym }));
        custom
            .chain(built_in)
            .find(|key| key.resolve(overrides, &resolve_default) == Some(action))
    }

    /// Canonical spelling accepted by [Binding::parse]. Unknown keysyms have no hint.
    pub fn label(self) -> Option<String> {
        let mut label = String::new();
        for (active, prefix) in [
            (self.mods.ctrl(), "Ctrl+"),
            (self.mods.alt(), "Alt+"),
            (self.mods.shift(), "Shift+"),
            (self.mods.logo(), "Super+"),
        ] {
            if active {
                label.push_str(prefix);
            }
        }
        if let Some((name, _)) = NAMED.iter().find(|(_, key)| *key == self.sym) {
            label.push_str(name);
        } else if (0xffbe..=0xffe0).contains(&self.sym) {
            write!(label, "F{}", self.sym - 0xffbd).expect("writing to a String cannot fail");
        } else if (0x21..=0x7e).contains(&self.sym) {
            label.push((self.sym as u8 as char).to_ascii_uppercase());
        } else {
            return None;
        }
        Some(label)
    }
}

fn symbol(name: &str) -> Option<u32> {
    if let Some((_, key)) = NAMED.iter().find(|(alias, _)| *alias == name) {
        return Some(*key);
    }
    Some(match name {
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
