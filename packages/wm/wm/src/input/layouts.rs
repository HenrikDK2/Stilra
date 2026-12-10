//! Seat layout configuration and group selection.

use super::State;
use crate::trace::Event;
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
};

use stilra_keymap::{Keymap, Modifier, ModifierState, compile_layouts};
use wm_core::config::Config;
use wm_core::keymap::ALT;

const ISO_LEVEL3_SHIFT: u32 = 0xfe03;

#[derive(PartialEq, Eq)]
struct Layout {
    name: String,
    group: u32,
    right_alt: u32,
}

/// Validated layouts and their compiled XKB keymap.
#[derive(PartialEq, Eq)]
pub(crate) struct PreparedLayouts {
    source: Box<str>,
    choices: Vec<Layout>,
    level_three: u32,
}

impl PreparedLayouts {
    pub fn load(config: &mut Config, path: Option<&Path>) -> Result<Option<Self>, String> {
        if config.keyboard_layouts.is_empty() {
            if config.keyboard_keymap.is_some() {
                return Err("keyboard-keymap requires keyboard-layouts".into());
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
                .map_err(|error| format!("{}: {error}", file.display()))?
        } else {
            compile_layouts(&config.keyboard_layouts)?
        };
        let keymap = Keymap::parse(&source).map_err(|error| error.to_string())?;
        let groups = keymap.group_count();

        if !custom && groups as usize != config.keyboard_layouts.len() {
            return Err("compiled keyboard keymap has a different number of layout groups".into());
        }

        let level_three = keymap.modifier_mask(Modifier::LevelThree);
        let mut choices = Vec::new();

        for (index, name) in config.keyboard_layouts.iter().enumerate() {
            let group = index as u32;

            if group >= groups || choices.iter().any(|layout: &Layout| layout.name == *name) {
                return Err(format!("invalid or duplicate keyboard layout {name}"));
            }

            let state = ModifierState {
                group,
                ..ModifierState::default()
            };

            let altgr = keymap
                .lookup(super::keymap::KEY_RIGHT_ALT, &state)
                .is_some_and(|key| key.keysym == ISO_LEVEL3_SHIFT);
            choices.push(Layout {
                name: name.clone(),
                group,
                right_alt: if altgr { level_three } else { ALT },
            });
        }

        Ok(Some(Self {
            source: source.into(),
            choices,
            level_three,
        }))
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
pub(crate) struct Layouts {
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

    pub fn alt_masks(&self) -> (u32, u32) {
        (ALT | self.prepared.level_three, self.active().right_alt)
    }

    pub fn keymap(&self) -> (&File, u32) {
        (&self.keymap, self.prepared.source.len() as u32 + 1)
    }
}

impl State {
    pub(crate) fn configure_keyboard_layouts(
        &mut self,
        prepared: Option<PreparedLayouts>,
    ) -> io::Result<()> {
        if self
            .seat
            .keyboard_layouts
            .as_ref()
            .map(|layouts| &layouts.prepared)
            == prepared.as_ref()
        {
            return Ok(());
        }

        let previous_alt_mask = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or(ALT, |layout| layout.alt_masks().0);
        self.seat.keyboard_layouts = if let Some(prepared) = prepared {
            let keymap = prepared.keymap_file()?;
            let index = self
                .seat
                .keyboard_layouts
                .as_ref()
                .and_then(|layouts| {
                    prepared
                        .choices
                        .iter()
                        .position(|layout| layout.name == layouts.active().name)
                })
                .unwrap_or(0);

            Some(Layouts {
                prepared,
                keymap,
                index,
            })
        } else {
            None
        };
        self.seat.mods[0] &= !previous_alt_mask;
        self.seat.mods[0] = self.configured_alt(self.seat.mods[0]);
        self.seat.mods[3] = self
            .seat
            .keyboard_layouts
            .as_ref()
            .map_or(self.seat.source_keyboard_group, Layouts::group);
        self.send_keymap();
        self.send_modifiers();
        self.trace_layout();

        Ok(())
    }

    pub(crate) fn next_keyboard_layout(&mut self) {
        let Some(layouts) = &mut self.seat.keyboard_layouts else {
            return;
        };

        if self.session_lock.locked() || !layouts.switchable() {
            return;
        }

        layouts.index = (layouts.index + 1) % layouts.prepared.choices.len();
        let index = layouts.index;
        self.modifiers(self.seat.mods);
        self.trace_layout();
        self.programs.show_layout(index);
    }

    fn trace_layout(&mut self) {
        self.broadcast_keyboard_layout();

        if !self.trace.enabled() {
            return;
        }

        let text = if let Some(layouts) = &self.seat.keyboard_layouts {
            format!(
                "keyboard-layout {} {}",
                layouts.index,
                layouts.active().name
            )
        } else {
            "keyboard-layout none".into()
        };
        self.trace.push(Event::Text(text.into()));
    }
}
