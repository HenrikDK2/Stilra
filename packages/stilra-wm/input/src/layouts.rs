//! Seat layout configuration and group selection.

use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};

use stilra_keymap::{Keymap, Modifier, ModifierState, compile_layouts};
use wm_core_api::keymap::ALT;
use wm_settings::config::Config;

const ISO_LEVEL3_SHIFT: u32 = 0xfe03;

#[derive(PartialEq, Eq)]
struct Layout {
    name: String,
    group: u32,
    right_alt: u32,
    caps: [u32; 256],
    /// Whether its unshifted keys type Latin letters.
    latin: bool,
}

/// Validated layouts and their compiled XKB keymap.
#[derive(PartialEq, Eq)]
pub struct PreparedLayouts {
    source: Box<str>,
    choices: Vec<Layout>,
    level_three: u32,
}

/// Failure while loading or validating configured keyboard layouts.
#[derive(Debug)]
pub enum LayoutsError {
    KeymapWithoutLayouts,
    ReadKeymap {
        path: std::path::PathBuf,
        source: io::Error,
    },
    Compile(stilra_keymap::CompileLayoutsError),
    Parse(stilra_keymap::Error),
    GroupCountMismatch,
    InvalidOrDuplicateLayout(String),
}

impl std::fmt::Display for LayoutsError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeymapWithoutLayouts => {
                out.write_str("keyboard-keymap requires keyboard-layouts")
            }
            Self::ReadKeymap { path, source } => write!(out, "{}: {source}", path.display()),
            Self::Compile(source) => write!(out, "{source}"),
            Self::Parse(source) => write!(out, "{source}"),
            Self::GroupCountMismatch => {
                out.write_str("compiled keyboard keymap has a different number of layout groups")
            }
            Self::InvalidOrDuplicateLayout(name) => {
                write!(out, "invalid or duplicate keyboard layout {name}")
            }
        }
    }
}

impl std::error::Error for LayoutsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ReadKeymap { source, .. } => Some(source),
            Self::Compile(source) => Some(source),
            Self::Parse(source) => Some(source),
            Self::KeymapWithoutLayouts
            | Self::GroupCountMismatch
            | Self::InvalidOrDuplicateLayout(_) => None,
        }
    }
}

impl PreparedLayouts {
    pub fn load(config: &mut Config, path: Option<&Path>) -> Result<Option<Self>, LayoutsError> {
        if config.keyboard_layouts.is_empty() {
            if config.keyboard_keymap.is_some() {
                return Err(LayoutsError::KeymapWithoutLayouts);
            }

            let system = std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_default();

            if system.trim().is_empty() {
                return Ok(None);
            }

            config.keyboard_layouts = system.split(',').map(|name| name.trim().into()).collect();
        }

        let custom = config.keyboard_keymap.is_some();

        let source = if let Some(file) = &config.keyboard_keymap {
            let directory = path.and_then(Path::parent).unwrap_or(Path::new("."));
            let file = directory.join(file);
            std::fs::read_to_string(&file)
                .map_err(|source| LayoutsError::ReadKeymap { path: file, source })?
        } else {
            compile_layouts(&config.keyboard_layouts).map_err(LayoutsError::Compile)?
        };

        let keymap = Keymap::parse(&source).map_err(LayoutsError::Parse)?;
        let groups = keymap.group_count();

        if !custom && groups as usize != config.keyboard_layouts.len() {
            return Err(LayoutsError::GroupCountMismatch);
        }

        let level_three = keymap.modifier_mask(Modifier::LevelThree);
        let mut choices = Vec::new();

        for (index, name) in config.keyboard_layouts.iter().enumerate() {
            let group = index as u32;

            // perf-ok: small fixed list (keyboard layout groups)
            if group >= groups || choices.iter().any(|layout: &Layout| layout.name == *name) {
                return Err(LayoutsError::InvalidOrDuplicateLayout(name.clone()));
            }

            let state = ModifierState {
                group,
                ..ModifierState::default()
            };

            let altgr = keymap
                .lookup(stilra_input::keys::KEY_RIGHT_ALT, &state)
                .is_some_and(|key| key.keysym == ISO_LEVEL3_SHIFT);
            choices.push(Layout {
                name: name.clone(),
                group,
                latin: (0..u32::from(u8::MAX)).any(|key| {
                    keymap
                        .lookup(key, &state)
                        .is_some_and(|key| key.keysym == u32::from(b'a'))
                }),
                // The active XKB level decides whether Caps holds LevelThree or toggles Lock.
                caps: std::array::from_fn(|mods| {
                    let state = ModifierState {
                        depressed: mods as u32,
                        ..state
                    };
                    match keymap
                        .lookup(crate::KEY_CAPS_LOCK, &state)
                        .map(|key| key.keysym)
                    {
                        Some(ISO_LEVEL3_SHIFT) => level_three,
                        Some(0xffe5) => crate::LOCK_MODIFIER,
                        _ => 0,
                    }
                }),
                right_alt: if altgr { level_three } else { ALT },
            });
        }

        Ok(Some(Self {
            source: source.into(),
            choices,
            level_three,
        }))
    }

    /// Keeps only the first layout that types Latin letters, for a login screen that cannot
    /// switch layouts: `ru,us` must not lock out a Latin password. `None` when there is none.
    pub fn into_login(mut self) -> Option<Self> {
        let first = self.choices.iter().position(|layout| layout.latin)?;
        self.choices.swap(0, first);
        self.choices.truncate(1);

        Some(self)
    }

    fn keymap_file(&self) -> io::Result<File> {
        let mut keymap = stilra_sys::memory::anonymous_file()?;
        keymap.write_all(self.source.as_bytes())?;
        keymap.write_all(&[0])?;
        stilra_sys::memory::seal(&keymap)?;

        Ok(keymap)
    }
}

/// One configured keymap and its selected group.
pub struct Layouts {
    prepared: PreparedLayouts,
    keymap: File,
    index: usize,
}

impl Layouts {
    fn active(&self) -> &Layout {
        &self.prepared.choices[self.index]
    }

    pub fn group(&self) -> u32 {
        self.active().group
    }

    pub fn indicator(&self) -> (u32, &str) {
        (self.index as u32, &self.active().name)
    }

    pub fn switchable(&self) -> bool {
        self.prepared.choices.len() > 1
    }

    pub(crate) fn caps_action(&self, mods: [u32; 4]) -> u32 {
        self.active().caps[((mods[0] | mods[1] | mods[2]) & 255) as usize]
    }

    pub fn alt_masks(&self) -> (u32, u32) {
        (ALT | self.prepared.level_three, self.active().right_alt)
    }

    pub fn keymap(&self) -> (&File, u32) {
        (&self.keymap, self.prepared.source.len() as u32 + 1)
    }

    pub fn prepared(&self) -> &PreparedLayouts {
        &self.prepared
    }

    /// Layouts of `prepared`, keeping the layout of `previous` selected when it
    /// is still configured.
    pub fn build(prepared: PreparedLayouts, previous: Option<&Self>) -> io::Result<Self> {
        let keymap = prepared.keymap_file()?;
        let index = previous
            .and_then(|layouts| {
                prepared
                    .choices
                    .iter()
                    .position(|layout| layout.name == layouts.active().name)
            })
            .unwrap_or(0);

        Ok(Self {
            prepared,
            keymap,
            index,
        })
    }

    /// Selects the next layout and returns its index.
    pub fn advance(&mut self) -> usize {
        self.index = (self.index + 1) % self.prepared.choices.len();
        self.index
    }

    /// Trace line of the selected layout.
    pub fn trace_text(layouts: Option<&Self>) -> String {
        if let Some(layouts) = layouts {
            format!(
                "keyboard-layout {} {}",
                layouts.index,
                layouts.active().name
            )
        } else {
            "keyboard-layout none".into()
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    const FIXTURES: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../libs/platform/keymap/tests/fixtures"
    );
    const RU_GR_US: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/layouts/ru-gr-us.xkb");

    fn login(layouts: &[&str], keymap: &str) -> Option<(String, u32)> {
        let mut config = Config::default();
        config.keyboard_layouts = layouts.iter().map(|name| (*name).into()).collect();
        config.keyboard_keymap = Some(keymap.into());
        let prepared = PreparedLayouts::load(&mut config, None).unwrap().unwrap();
        let layouts = Layouts::build(prepared.into_login()?, None).unwrap();

        assert!(!layouts.switchable());
        Some((layouts.active().name.clone(), layouts.group()))
    }

    #[test]
    fn login_uses_the_first_layout_that_types_latin_letters() {
        let real = |name: &str| login(&[name], &format!("{FIXTURES}/{name}.xkb"));

        assert_eq!(real("dk"), Some(("dk".into(), 0)));
        assert_eq!(real("us"), Some(("us".into(), 0)));
        assert_eq!(real("gr"), None);
        assert_eq!(login(&["ru", "gr", "us"], RU_GR_US), Some(("us".into(), 2)));
        assert_eq!(login(&["ru", "gr"], RU_GR_US), None);
    }
}
