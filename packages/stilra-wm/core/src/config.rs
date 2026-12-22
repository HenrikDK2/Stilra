use crate::{
    action::{Action, Direction},
    focus::WORKSPACES,
    keymap::{self, Mods},
    layout::{Gaps, Layout},
};

use std::collections::BTreeMap;

mod animations;
mod app;
mod color;
mod combo;
mod combo_label;
mod idle;
mod indicator;
mod input;
mod named_output;
mod outline;
mod parser;
mod screenshare;

pub use animations::{Animations, Curve, Motion};
pub(crate) use app::MAX_TILE_SLOTS;
pub use app::{App, Effects, Window};
pub use color::{
    ColorTuning, HdrMetadata, HdrMode, Moment, NightLight, Phase, SdrGamut, TimeOfYear,
};

pub use combo::{Combo, HostKey};
pub use input::{
    DEFAULT_REPEAT, InputRule, SwipeAction, output as input_output, repeat as key_repeat,
    resolve as resolve_input,
};

pub use idle::Idle;
pub use indicator::{FocusIndicator, IndicatorMode, IndicatorStyle};
pub use named_output::{Mode, NamedOutput, Vrr, WorkspaceMode, monitor_settings};
pub use outline::Outline;
pub use parser::Diagnostic;
pub use screenshare::{
    Direct, ExcludeMatch, ExcludeMode, ExcludeRule, NOTIFICATIONS_LAYER, Remember, ResizeMode,
    Screenshare, ShareSettings, StreamSize,
};
pub use stilra_config::command_words;

/// Built-in configuration printed by `stilra config default`.
pub const DEFAULT_CONFIG: &str = concat!(
    "# Generated defaults. Edit freely. Delete a line to keep the built-in default.\n",
    "# Settings guide: docs/usage/configuration.md.",
    " `stilra config default` prints this file.\n\n",
    include_str!("config/default-layouts.conf"),
    include_str!("config/default.conf")
);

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
    /// Changes to ordinary or window-move defaults. `None` removes a binding.
    overrides: BTreeMap<Combo, Option<Action>>,
    /// Command lines of `spawn` actions, indexed by `Action::Spawn`; no duplicates.
    /// The built-in binding commands (`keymap::DEFAULT_COMMANDS`) come first.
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
            commands: keymap::DEFAULT_COMMANDS.map(String::from).to_vec(),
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

    /// During a window move Shift+Tab carries the window, with or without Mod held.
    pub fn drag_tab(&self, binding_mod: Mods, modifiers: Mods) -> bool {
        (modifiers == Mods::SHIFT || modifiers == binding_mod | Mods::SHIFT)
            && !self.overrides.contains_key(&Combo {
                modifiers,
                key: stilra_input::keys::KEY_TAB,
            })
    }

    /// The combo bound to the profile key, if the config binds one.
    pub fn profile_combo(&self) -> Option<Combo> {
        self.overrides.iter().find_map(|(combo, action)| {
            matches!(action, Some(Action::ProfileToggle | Action::ProfileDump)).then_some(*combo)
        })
    }

    /// The notice shown when the profile key starts a recording.
    pub fn profile_notice(&self) -> String {
        combo_label::profile_notice(self.profile_combo())
    }

    pub fn action(&self, binding_mod: crate::keymap::Mods, combo: Combo) -> Option<Action> {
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

/// Whether Xwayland may use glamor (DRI3) when a render node exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum XwaylandAcceleration {
    /// Glamor when a render node exists; one retry on shm if it fails to start.
    #[default]
    Auto,
    /// Always `-shm`: no DRI3, software GL for X11 clients.
    Off,
}

/// Parsed configuration file with defaults applied by `Config::parse`.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Config {
    pub vrr: Vrr,
    /// `output { hdr }`: default for outputs without their own `hdr`; `None`
    /// follows the output's capabilities.
    pub hdr: Option<HdrMode>,
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
    pub color: ColorTuning,
    /// Output scale in 120ths (`output { scale }`); `None` means 1.
    pub scale_120: Option<u32>,
    /// How X11 clients are scaled (`output { xwayland-scale }`).
    pub xwayland_scale: XwaylandScale,
    /// Xwayland glamor policy (`output { xwayland-acceleration }`).
    pub xwayland_acceleration: XwaylandAcceleration,
    /// `output NAME { ... }` blocks.
    pub named_outputs: Vec<NamedOutput>,
    /// `output { workspaces }`.
    pub workspaces: WorkspaceMode,
    /// Settings that contradict each other. The first one applies; the rest of the
    /// configuration works.
    pub warnings: Vec<Diagnostic>,
    /// Top-level gaps; layouts without their own gaps inherit them.
    gaps: Gaps,
    pub window: Effects,
    pub theme: stilra_config::Theme,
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
    /// `focus-indicator` and `focus-indicator-style`.
    pub focus_indicator: FocusIndicator,
    /// `None`: no `panel` setting, so the panel starts when its binary exists.
    pub panel: Option<bool>,
    pub notifications: Option<bool>,
    /// Arguments of the wallpaper, first for every monitor, then after `--output NAME` for
    /// one. `None`: no `wallpaper` block, so the wallpaper starts with its defaults.
    pub wallpaper: Option<Vec<String>>,
    /// `wallpaper = off`.
    pub wallpaper_off: bool,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
    /// `bell`: command started when a client rings the system bell.
    pub bell: Option<String>,
    /// `bell-flash`: flash an output when a client rings the system bell. Defaults to off.
    pub bell_flash: Option<bool>,
    /// Automatically save rolling profiles after severe or repeated frame misses.
    pub profile_auto_dump: Option<bool>,
    /// `profile-session-max`: disk cap in MiB for the `STILRA_PROFILE=1` session recording.
    pub profile_session_max_mib: Option<u32>,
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
        ["screenshot", "region"] => Action::Screenshot { full: false },
        ["screenshot", "output"] => Action::Screenshot { full: true },
        ["keyboard-layout", "next"] => Action::NextKeyboardLayout,
        ["launcher"] => Action::Launcher,
        ["float"] => Action::Float,
        ["fullscreen"] => Action::Fullscreen,
        ["exit"] => Action::Exit,
        ["profile", "toggle"] => Action::ProfileToggle,
        ["profile-dump"] => Action::ProfileDump,
        ["report"] => Action::IssueReport,
        ["close"] => Action::Close,
        ["window", "next"] => Action::NextWindow,
        ["workspace", "overview"] => Action::WorkspaceOverview,
        ["share", "private"] => Action::SharePrivate,
        ["share", "stop"] => Action::ShareStop,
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
    pub fn parse(source: &str, modifier: crate::keymap::Mods) -> Result<Self, Vec<Diagnostic>> {
        let defaults = parser::parse(DEFAULT_CONFIG, modifier, Self::default())?;

        let mut config = if source == DEFAULT_CONFIG {
            defaults
        } else if let Some(migrated) = migrate_generated_launcher(source) {
            parser::parse(&migrated, modifier, defaults)?
        } else {
            parser::parse(source, modifier, defaults)?
        };

        if config.layouts.is_empty() {
            let master = Layout::new("master-stack".into(), vec![1.0, 1.0], vec![0, 1], 1, false);
            let mut centered = Layout::new(
                "centered".into(),
                vec![1.0, 2.0, 1.0],
                vec![1, 2, 0],
                2,
                true,
            );
            centered.alternate = Some(0);
            config.layouts = vec![master, centered];
        }

        for layout in &mut config.layouts {
            layout.gaps.inner = layout.gaps.inner.or(config.gaps.inner);
            layout.gaps.outer = layout.gaps.outer.or(config.gaps.outer);
        }

        config.keys.index_pass_rules();

        Ok(config)
    }
}

fn migrate_generated_launcher(source: &str) -> Option<String> {
    const GENERATED_HEADER: &str =
        "# Generated defaults. Edit freely. Delete a line to keep the built-in default.\n";
    const LEGACY: &str =
        "\n# Launcher shortcut command (program and optional arguments).\nlauncher = lookapp\n";
    const MIGRATED: &str =
        "\n# Launcher shortcut command (program and optional arguments).\n# launcher = lookapp\n";

    // Keep diagnostics on their original lines and preserve any later override.
    (source.starts_with(GENERATED_HEADER) && source.contains(LEGACY))
        .then(|| source.replacen(LEGACY, MIGRATED, 1))
}
