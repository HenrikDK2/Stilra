use crate::{
    action::{Action, Direction},
    focus::WORKSPACES,
    keymap::{self, ALT},
    layout::{Gaps, Layout},
};

use std::collections::BTreeMap;

mod animations;
mod app;
mod color;
mod combo;
mod idle;
mod input;
mod named_output;
mod outline;
mod parser;
mod screenshare;

pub use animations::{Animations, Curve, Motion};
pub use app::{App, Effects, Window, command_words};
pub use color::{ColorTuning, Moment, NightLight, Phase, TimeOfYear};
pub use combo::{Combo, HostKey};
pub use input::{
    DEFAULT_REPEAT, InputRule, SwipeAction, output as input_output, repeat as key_repeat,
    resolve as resolve_input,
};

pub use idle::Idle;
pub use named_output::{Mode, NamedOutput};
pub use outline::Outline;
pub use parser::Diagnostic;
pub use screenshare::{
    Direct, ExcludeMatch, ExcludeMode, ExcludeRule, Remember, ResizeMode, Screenshare,
    ShareSettings, StreamSize,
};

/// Built-in configuration printed by `--default-config`.
pub const DEFAULT_CONFIG: &str = concat!(
    "# Generated defaults. Edit freely. Delete a line to keep the built-in default.\n\n",
    include_str!("config/default-layouts.conf"),
    include_str!("config/default.conf")
);

/// Command of the default `Mod+E` binding, at `keymap::FILES_COMMAND`.
const DEFAULT_FILES: &str = "files";
/// Command of the default `Mod+L` binding, at `keymap::LOCK_COMMAND`.
const DEFAULT_LOCK: &str = "lock";

/// A shortcut passed to apps matching `pattern`.
/// `exclusive` marks entries from `exclusive-keys`; `global-keys` entries are shared.
#[derive(PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub struct PassRule {
    pub combo: Combo,
    pub exclusive: bool,
    pattern: String,
}

impl PassRule {
    pub fn matches(&self, id: &str) -> bool {
        app::matches(&self.pattern, id)
    }
}

/// Key bindings: configured changes to the default keymap and app pass rules.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Keys {
    /// Bindings that differ from `keymap::lookup`; `None` removes a default binding.
    overrides: BTreeMap<Combo, Option<Action>>,
    /// Command lines of `spawn` actions, indexed by `Action::Spawn`; no duplicates.
    /// The default `files` command is always first.
    pub commands: Vec<String>,
    pub pass: Vec<PassRule>,
    /// `tile-drag-key`: evdev key, or either Shift key by default.
    pub tile_drag_key: Option<u32>,
    /// `pass` indexed by combo, sorted for binary search; `true` marks exclusive.
    /// An exclusive rule wins over a shared rule for the same combo.
    pass_modes: Vec<(Combo, bool)>,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            overrides: BTreeMap::new(),
            commands: vec![DEFAULT_FILES.into(), DEFAULT_LOCK.into()],
            pass: Vec::new(),
            tile_drag_key: None,
            pass_modes: Vec::new(),
        }
    }
}

impl Keys {
    /// Returns the `Action::Spawn` index of `command`, adding it when new.
    fn spawn_index(&mut self, command: &str) -> usize {
        if let Some(index) = self.commands.iter().position(|known| known == command) {
            return index;
        }

        self.commands.push(command.into());

        self.commands.len() - 1
    }

    pub fn pass_mode(&self, combo: Combo) -> Option<bool> {
        self.pass_modes
            .binary_search_by_key(&combo, |&(key, _)| key)
            .ok()
            .map(|i| self.pass_modes[i].1)
    }

    fn index_pass_rules(&mut self) {
        self.pass_modes = self.pass.iter().map(|r| (r.combo, r.exclusive)).collect();
        self.pass_modes
            .sort_unstable_by_key(|&(key, exclusive)| (key, !exclusive));
        self.pass_modes.dedup_by_key(|r| r.0);
    }

    pub fn action(&self, binding_mod: u32, combo: Combo) -> Option<Action> {
        self.overrides
            .get(&combo)
            .copied()
            .unwrap_or_else(|| keymap::lookup(binding_mod, combo.modifiers, combo.key))
    }
}

/// How X11 clients meet the output scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XwaylandScale {
    /// X coordinates are physical pixels; clients draw at output size.
    #[default]
    Native,
    /// X clients draw at scale 1 and the compositor scales them up.
    Upscale,
}

/// Parsed configuration file with defaults applied by `Config::parse`.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Config {
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
    pub color: ColorTuning,
    /// Output scale in 120ths (`output { scale }`); `None` means 1.
    pub scale_120: Option<u32>,
    /// How X11 clients are scaled (`output { xwayland-scale }`).
    pub xwayland_scale: XwaylandScale,
    /// `output NAME { ... }` blocks.
    pub named_outputs: Vec<NamedOutput>,
    /// Top-level gaps; layouts without their own gaps inherit them.
    gaps: Gaps,
    pub window: Effects,
    pub outline: Outline,
    pub animations: Animations,
    pub input: Vec<InputRule>,
    pub keyboard_layouts: Vec<String>,
    pub keyboard_keymap: Option<String>,
    /// `workspace-swipe`: whether three- and four-finger swipes switch workspaces; default yes.
    pub workspace_swipe: Option<bool>,
    /// Horizontal left/right actions for three and four fingers.
    pub swipe_actions: [[Option<SwipeAction>; 2]; 2],
    pub idle: Idle,
    pub apps: Vec<App>,
    pub layouts: Vec<Layout>,
    pub keys: Keys,
    pub disable_tearing: bool,
    /// `focus-follows-mouse = no`: keyboard focus moves only on click.
    pub click_to_focus: bool,
    /// `None`: no `panel` setting, so the panel starts when its binary exists.
    pub panel: Option<bool>,
    /// `None`: no `wallpaper` block, so the wallpaper starts with its defaults.
    pub wallpaper: Option<Vec<String>>,
    /// `wallpaper = off`.
    pub wallpaper_off: bool,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
    /// `bell`: command started when a client rings the system bell.
    pub bell: Option<String>,
    /// `bell-flash`: flash an output when a client rings the system bell. Defaults to off.
    pub bell_flash: Option<bool>,
    /// `nested-host-key`: releases input capture in a nested session.
    pub nested_host_key: HostKey,
    pub screenshare: Screenshare,
}

/// Converts 1-based workspace text to a workspace index.
fn workspace_index(text: &str) -> Option<usize> {
    let number = text.parse::<usize>().ok()?;
    // Configuration text numbers workspaces from 1.
    (1..=WORKSPACES).contains(&number).then(|| number - 1)
}

/// Converts the words of a binding value to its action.
fn action(args: &[&str]) -> Option<Action> {
    Some(match args {
        ["terminal"] => Action::Terminal,
        ["panel", "clock"] => Action::PanelClock,
        ["panel", "status"] => Action::PanelStatus,
        ["keyboard-layout", "next"] => Action::NextKeyboardLayout,
        ["launcher"] => Action::Launcher,
        ["float"] => Action::Float,
        ["fullscreen"] => Action::Fullscreen,
        ["exit"] => Action::Exit,
        ["close"] => Action::Close,
        ["share", "switch"] => Action::ShareSwitch,
        ["share", "private"] => Action::SharePrivate,
        ["share", "stop"] => Action::ShareStop,
        ["screenshot"] => Action::Screenshot,
        ["layout", dir @ ("next" | "prev")] => Action::CycleLayout {
            forward: *dir == "next",
        },
        [op @ ("focus" | "move"), dir] => {
            let direction = match *dir {
                "left" => Direction::Left,
                "right" => Direction::Right,
                "up" => Direction::Up,
                "down" => Direction::Down,
                _ => return None,
            };

            if *op == "focus" {
                Action::Focus(direction)
            } else {
                Action::Swap(direction)
            }
        }
        [op @ ("workspace" | "send"), number] => {
            let index = workspace_index(number)?;

            if *op == "send" {
                Action::Send(index)
            } else {
                Action::Workspace(index)
            }
        }
        _ => return None,
    })
}

impl Config {
    /// Parses configuration text; `modifier` is the modifier bit `Mod` stands for.
    pub fn parse(source: &str, modifier: u32) -> Result<Self, Vec<Diagnostic>> {
        let mut config = if source == DEFAULT_CONFIG {
            parser::parse(source, modifier, Self::default())?
        } else {
            let mut defaults = parser::parse(DEFAULT_CONFIG, modifier, Self::default())?;
            let layouts = std::mem::take(&mut defaults.layouts);
            let mut configured = parser::parse(source, modifier, defaults)?;

            if configured.layouts.is_empty() {
                configured.layouts = layouts;
            }

            configured
        };

        for layout in &mut config.layouts {
            layout.gaps.inner = layout.gaps.inner.or(config.gaps.inner);
            layout.gaps.outer = layout.gaps.outer.or(config.gaps.outer);
        }

        config.keys.index_pass_rules();

        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_config_matches_defaults() {
        for modifier in [ALT, keymap::SUPER] {
            let layout_text = include_str!("config/default-layouts.conf");
            let mut defaults = parser::parse(layout_text, modifier, Config::default()).unwrap();
            defaults.terminal = Some("foot".to_owned());
            defaults.launcher = Some("lookapp".to_owned());
            let shipped = Config::parse(DEFAULT_CONFIG, modifier).unwrap();

            assert_eq!(shipped, defaults);
            assert_eq!(Config::parse("", modifier).unwrap(), shipped);
        }
    }
}
