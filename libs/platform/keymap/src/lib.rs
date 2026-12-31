//! XKB v1 text keymap for Wayland clients: evdev keycode + modifier state ->
//! keysym and character.
//!
//! Parse the keymap from `wl_keyboard.keymap` once with [`Keymap::from_bytes`],
//! keep a [`ModifierState`] from `wl_keyboard.modifiers`, and call
//! [`Keymap::lookup`] per `wl_keyboard.key`. Lookups index flat tables and
//! never allocate. Encode text with [`char::encode_utf8`] into a stack buffer.
//!
//! Matches libxkbcommon's `xkb_state_key_get_one_sym` and
//! `xkb_state_key_get_utf32` for the key types, Caps Lock transformation and
//! group handling in keymaps compositors send, except: a level with several
//! keysyms reports its first, and Control does not turn letters into C0 codes.

#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap"
    )
)]

mod compile;
mod keysym;
pub mod keysyms;
mod lexer;
mod parse;
mod state;

pub use state::{Modifier, ModifierState, RepeatInfo};

use std::fmt;

/// Plain US keymap text (`xkb_v1`), what a compositor sends as `wl_keyboard.keymap`.
pub const US_XKB: &str = include_str!("us.xkb");
/// Compiled keymap with US and German groups in that order.
pub const US_DE_XKB: &str = include_str!("us-de.xkb");

/// Failure while compiling named XKB layouts with `xkbcli`.
#[derive(Debug)]
pub enum CompileLayoutsError {
    InvalidName,
    Spawn {
        layout: String,
        source: std::io::Error,
    },
    Failed {
        layout: String,
        stderr: String,
    },
    InvalidUtf8(std::string::FromUtf8Error),
}

impl fmt::Display for CompileLayoutsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName => formatter.write_str("invalid keyboard layout name"),
            Self::Spawn { layout, source } => {
                write!(formatter, "could not run xkbcli for {layout}: {source}")
            }
            Self::Failed { layout, stderr } => {
                write!(
                    formatter,
                    "could not compile keyboard layouts {layout}: {stderr}"
                )
            }
            Self::InvalidUtf8(source) => write!(formatter, "invalid xkbcli output: {source}"),
        }
    }
}

impl std::error::Error for CompileLayoutsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } => Some(source),
            Self::InvalidUtf8(source) => Some(source),
            Self::InvalidName | Self::Failed { .. } => None,
        }
    }
}

/// Compile named XKB layouts to a single Wayland v1 keymap with `xkbcli`.
///
/// Run at startup or on a worker because this waits for the compiler.
///
/// ```no_run
/// let keymap = stilra_keymap::compile_layouts(&["dk".into(), "us".into()])?;
/// # Ok::<(), stilra_keymap::CompileLayoutsError>(())
/// ```
pub fn compile_layouts(layouts: &[String]) -> Result<String, CompileLayoutsError> {
    if layouts.is_empty()
        || layouts.iter().any(|name| {
            name.is_empty()
                || name.starts_with('-')
                || name.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        })
    {
        return Err(CompileLayoutsError::InvalidName);
    }
    let layout = layouts.join(",");
    let layout_arg = format!("--layout={layout}");
    let output = std::process::Command::new("xkbcli")
        .args(["compile-keymap", "--format", "1", &layout_arg])
        .output()
        .map_err(|source| CompileLayoutsError::Spawn {
            layout: layout.clone(),
            source,
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(CompileLayoutsError::Failed { layout, stderr });
    }

    String::from_utf8(output.stdout).map_err(CompileLayoutsError::InvalidUtf8)
}

/// Real modifier bit of Lock (Caps Lock) in wl_keyboard modifier masks.
const LOCK: u32 = 1 << 1;

/// Offset between evdev keycodes (wl_keyboard.key) and XKB keycodes.
const EVDEV_OFFSET: u32 = 8;

/// Compiled keymap: compact tables indexed by evdev keycode.
pub struct Keymap {
    /// Indexed by evdev keycode; keys the keymap does not define are empty.
    keys: Vec<Key>,
    groups: Vec<Group>,
    levels: Vec<Level>,
    types: Vec<KeyType>,
    entries: Vec<TypeEntry>,

    /// Resolved masks for [`Modifier`], indexed by its discriminant.
    modifier_masks: [u32; Modifier::COUNT],
}

#[derive(Clone, Copy, Default)]
struct Key {
    first_group: u32,
    group_count: u8,
    group_mode: parse::GroupMode,
    repeats: bool,
}

#[derive(Clone, Copy)]
struct Group {
    key_type: u16,
    level_count: u16,
    first_level: u32,
}

#[derive(Clone, Copy)]
struct Level {
    keysym: u32,

    /// Keysym while Caps Lock is on and the key type ignores Lock.
    caps_keysym: u32,

    text: Option<char>,
    caps_text: Option<char>,
}

/// Key type with modifier masks resolved to wl_keyboard mask bits.
#[derive(Clone, Copy)]
struct KeyType {
    mask: u32,
    first_entry: u32,
    entry_count: u32,
    level_count: u16,
}

#[derive(Clone, Copy)]
struct TypeEntry {
    modifiers: u32,
    level: u16,
    preserve: u32,
}

/// Result of a key lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lookup {
    /// XKB keysym value; see [`keysyms`] for common ones.
    pub keysym: u32,

    /// Character the key types, if any. Control keys yield their C0 code
    /// (Return is `'\r'`, BackSpace `'\u{8}'`); dead keys yield none.
    pub text: Option<char>,
}

/// Keymap text that could not be parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error {
    pub line: u32,
    pub message: &'static str,
}

impl Error {
    pub(crate) fn new(line: u32, message: &'static str) -> Self {
        Self { line, message }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "keymap line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

impl Keymap {
    /// Highest number of groups defined on any key.
    pub fn group_count(&self) -> u32 {
        u32::from(
            self.keys
                .iter()
                .map(|key| key.group_count)
                .max()
                .unwrap_or(0),
        )
    }

    /// Parses keymap text.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let source = parse::parse(text)?;
        Ok(compile::compile(&source))
    }

    /// Parses the bytes of a `wl_keyboard.keymap` mapping (NUL-terminated).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let end = bytes
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(bytes.len());
        let text = std::str::from_utf8(&bytes[..end]).map_err(|_| Error::new(1, "not UTF-8"))?;

        Self::parse(text)
    }

    /// Keysym and character for evdev keycode `key` (as in wl_keyboard.key).
    /// `None` when the key has no keysym in this state.
    pub fn lookup(&self, key: u32, state: &ModifierState) -> Option<Lookup> {
        let key = self.keys.get(key as usize)?;
        let group_index = resolve_group(state.group, key.group_count, key.group_mode)?;
        let group = self.groups[key.first_group as usize + group_index];
        let key_type = self.types[usize::from(group.key_type)];
        let modifiers = state.effective();
        let active = modifiers & key_type.mask;
        let first = key_type.first_entry as usize;
        let entries = &self.entries[first..first + key_type.entry_count as usize];
        let entry = entries.iter().find(|entry| entry.modifiers == active);
        let level_index = entry.map_or(0, |entry| entry.level);

        if level_index >= group.level_count {
            return None;
        }

        let level = self.levels[group.first_level as usize + usize::from(level_index)];
        let consumed = key_type.mask & !entry.map_or(0, |entry| entry.preserve);

        let (keysym, text) = if modifiers & LOCK & !consumed != 0 {
            (level.caps_keysym, level.caps_text)
        } else {
            (level.keysym, level.text)
        };

        (keysym != 0).then_some(Lookup { keysym, text })
    }

    /// Whether holding evdev keycode `key` repeats (letters do, modifiers do not).
    pub fn repeats(&self, key: u32) -> bool {
        self.keys.get(key as usize).is_some_and(|key| key.repeats)
    }

    /// Mask of `modifier` in wl_keyboard modifier masks.
    pub fn modifier_mask(&self, modifier: Modifier) -> u32 {
        self.modifier_masks[modifier as usize]
    }

    /// Whether `modifier` is active (depressed, latched or locked) in `state`.
    pub fn is_active(&self, modifier: Modifier, state: &ModifierState) -> bool {
        state.effective() & self.modifier_mask(modifier) != 0
    }

    /// Heap bytes held by the lookup tables.
    pub fn table_bytes(&self) -> usize {
        use std::mem::size_of;

        self.keys.capacity() * size_of::<Key>()
            + self.groups.capacity() * size_of::<Group>()
            + self.levels.capacity() * size_of::<Level>()
            + self.types.capacity() * size_of::<KeyType>()
            + self.entries.capacity() * size_of::<TypeEntry>()
    }
}

/// Effective group for a key with `count` groups, per its out-of-range mode.
fn resolve_group(group: u32, count: u8, mode: parse::GroupMode) -> Option<usize> {
    let count = u32::from(count);

    if count == 0 {
        return None;
    }

    if group < count {
        return Some(group as usize);
    }

    let group = match mode {
        parse::GroupMode::Wrap => group % count,
        parse::GroupMode::Clamp => count - 1,
        parse::GroupMode::Redirect(target) if u32::from(target) < count => u32::from(target),
        parse::GroupMode::Redirect(_) => 0,
    };

    Some(group as usize)
}

#[cfg(test)]
mod layout_arg_tests {
    use super::compile_layouts;

    #[test]
    fn compile_layouts_rejects_flag_like_or_empty_names() {
        assert!(compile_layouts(&[]).is_err());
        assert!(compile_layouts(&["--help".into()]).is_err());
        assert!(compile_layouts(&["us".into(), "-v".into()]).is_err());
        assert!(compile_layouts(&["us\n".into()]).is_err());
    }
}
