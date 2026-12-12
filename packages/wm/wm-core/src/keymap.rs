//! Default bindings: (modifiers, evdev key code) -> action.

use crate::action::{Action, Direction};

/// The compositor's one modifier set, in xkb modifier-state bits (the wire value of
/// `wl_keyboard.modifiers`). Client-side `stilra_wlclient::KeyMods` uses other bit values and
/// a Caps flag, so it is not shared; convert at the edge with [`Mods::from_xkb`]/[`Mods::xkb`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mods(u32);

/// Raw xkb masks for wire arithmetic on `seat.mods`; each is the matching [`Mods`] constant.
pub const SHIFT: u32 = Mods::SHIFT.xkb();
pub const CTRL: u32 = Mods::CTRL.xkb();
pub const ALT: u32 = Mods::ALT.xkb();
pub const SUPER: u32 = Mods::SUPER.xkb();

/// Modifier names the config accepts, as shown in diagnostics.
pub const MOD_NAMES: [&str; 5] = ["Mod", "Super", "Alt", "Shift", "Ctrl"];

impl Mods {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(1);
    pub const CTRL: Self = Self(4);
    pub const ALT: Self = Self(8);
    pub const SUPER: Self = Self(64);

    /// The xkb depressed-modifier mask as received from the seat.
    pub const fn from_xkb(bits: u32) -> Self {
        Self(bits)
    }

    /// The xkb mask for the wire.
    pub const fn xkb(self) -> u32 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// A lowercase config name; `mod` stands for `binding_mod`.
    pub fn from_name(name: &str, binding_mod: Self) -> Option<Self> {
        match name {
            "mod" => Some(binding_mod),
            "super" => Some(Self::SUPER),
            "alt" => Some(Self::ALT),
            "shift" => Some(Self::SHIFT),
            "ctrl" => Some(Self::CTRL),
            _ => None,
        }
    }
}

impl std::ops::BitOr for Mods {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOrAssign for Mods {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

/// Commands of the built-in `spawn` bindings: the first entries of `Keys::commands`.
pub const DEFAULT_COMMANDS: [&str; 10] = [
    "files",
    "osd power",
    "osd volume-up",
    "osd volume-down",
    "osd mute",
    "osd mic-mute",
    "osd brightness-up",
    "osd brightness-down",
    "lock",
    "stilra-task-manager",
];

/// Index of the built-in `files` command in `Keys::commands`.
pub const FILES_COMMAND: usize = 0;
/// Index of the built-in power menu command in `Keys::commands`.
pub const POWER_COMMAND: usize = 1;
const MIC_MUTE_COMMAND: usize = 5;

/// Hardware media keys without modifiers: evdev code and index in `DEFAULT_COMMANDS`.
const MEDIA_COMMANDS: [(u32, usize); 6] = [
    (115, 2),
    (114, 3),
    (113, 4),
    (248, MIC_MUTE_COMMAND),
    (225, 6),
    (224, 7),
];

/// Index of the built-in `lock` command in `Keys::commands`.
pub const LOCK_COMMAND: usize = 8;
const TASK_MANAGER_COMMAND: usize = 9;

// Linux evdev key codes (`linux/input-event-codes.h`).
const KEY_1: u32 = 2;
const KEY_0: u32 = 11;
const KEY_ESC: u32 = 1;
pub const KEY_TAB: u32 = 15;
const KEY_E: u32 = 18;
const KEY_P: u32 = 25;
const KEY_T: u32 = 20;
pub const KEY_W: u32 = 17;
pub(crate) const KEY_ENTER: u32 = 28;
const KEY_S: u32 = 31;
const KEY_D: u32 = 32;
const KEY_F: u32 = 33;
const KEY_X: u32 = 45;
const KEY_L: u32 = 38;
const KEY_M: u32 = 50;
const KEY_N: u32 = 49;
pub(crate) const KEY_SPACE: u32 = 57;
const KEY_F4: u32 = 62;
const KEY_PRINT: u32 = 99;
pub(crate) const KEY_UP: u32 = 103;
pub(crate) const KEY_LEFT: u32 = 105;
pub(crate) const KEY_RIGHT: u32 = 106;
pub(crate) const KEY_DOWN: u32 = 108;
pub(crate) const KEY_DELETE: u32 = 111;

/// Returns the default action for a key press.
///
/// `binding_mod` is the configured main modifier. Bindings fire on exactly
/// `binding_mod` or `binding_mod | SHIFT` except for fixed system shortcuts.
pub fn lookup(binding_mod: Mods, modifiers: Mods, key: u32) -> Option<Action> {
    use Action::*;

    if modifiers == Mods::CTRL | Mods::ALT && key == KEY_DELETE {
        return Some(Spawn(TASK_MANAGER_COMMAND));
    }

    if modifiers == Mods::ALT && key == KEY_F4 {
        return Some(Close);
    }

    if binding_mod != Mods::ALT && modifiers == Mods::ALT && key == KEY_TAB {
        return Some(NextWindow);
    }

    if key == KEY_PRINT && matches!(modifiers, Mods::NONE | Mods::SHIFT) {
        return Some(Screenshot {
            full: modifiers == Mods::SHIFT,
        });
    }

    if modifiers == Mods::SUPER && key == KEY_M {
        return Some(Spawn(MIC_MUTE_COMMAND));
    }

    if modifiers == Mods::NONE
        && let Some(&(_, command)) = MEDIA_COMMANDS.iter().find(|&&(code, _)| code == key)
    {
        return Some(Spawn(command));
    }

    let shifted = modifiers == binding_mod | Mods::SHIFT;

    if !shifted && modifiers != binding_mod {
        return None;
    }

    if let Some(direction) = arrow_direction(key) {
        return Some(if shifted {
            Swap(direction)
        } else {
            Focus(direction)
        });
    }

    // Number row 1..9, 0 selects workspaces 0..9.
    if (KEY_1..=KEY_0).contains(&key) {
        let workspace = (key - KEY_1) as usize;
        return Some(if shifted {
            Send(workspace)
        } else {
            Workspace(workspace)
        });
    }

    match (shifted, key) {
        (_, KEY_TAB) => Some(CycleLayout { forward: !shifted }),
        (false, KEY_ENTER) => Some(Terminal),
        (false, KEY_L) => Some(Spawn(LOCK_COMMAND)),
        (false, KEY_N) => Some(PanelClock),
        (false, KEY_S) => Some(PanelStatus),
        (false, KEY_SPACE) => Some(Launcher),
        (true, KEY_SPACE) => Some(NextKeyboardLayout),
        (false, KEY_W) => Some(WorkspaceOverview),
        (false, KEY_T) => Some(Float),
        (false, KEY_F) => Some(Fullscreen),
        (false, KEY_D) => Some(Close),
        (false, KEY_E) => Some(Spawn(FILES_COMMAND)),
        (false, KEY_ESC) => Some(Spawn(POWER_COMMAND)),
        (true, KEY_E) => Some(Exit),
        (true, KEY_P) => Some(SharePrivate),
        (true, KEY_X) => Some(ShareStop),
        _ => None,
    }
}

fn arrow_direction(key: u32) -> Option<Direction> {
    match key {
        KEY_LEFT => Some(Direction::Left),
        KEY_RIGHT => Some(Direction::Right),
        KEY_UP => Some(Direction::Up),
        KEY_DOWN => Some(Direction::Down),
        _ => None,
    }
}
