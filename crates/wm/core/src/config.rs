use crate::{
    action::{Action, Direction},
    keymap::{self, ALT, SHIFT, SUPER},
    layout::{Gaps, Layout},
};

use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Combo {
    pub modifiers: u32,
    pub key: u32,
}

impl Combo {
    fn parse(text: &str, binding_mod: u32) -> Option<Self> {
        let lowercase;
        let lower = if text.bytes().any(|c| c.is_ascii_uppercase()) {
            lowercase = text.to_ascii_lowercase();
            &lowercase
        } else {
            text
        };
        let mut parts = lower.rsplit('+');
        let name = parts.next().unwrap();
        let mut modifiers = 0;
        for part in parts {
            let bit = match part {
                "mod" => binding_mod,
                "super" => SUPER,
                "alt" => ALT,
                "shift" => SHIFT,
                "ctrl" => 4,
                _ => return None,
            };
            if modifiers & bit != 0 {
                return None;
            }
            modifiers |= bit;
        }
        let key = match name {
            "return" | "enter" => 28,
            "space" => 57,
            "tab" => 15,
            "escape" | "esc" => 1,
            "backspace" => 14,
            "up" => 103,
            "down" => 108,
            "left" => 105,
            "right" => 106,
            "f13" | "f14" | "f15" | "f16" | "f17" | "f18" | "f19" | "f20" | "f21" | "f22"
            | "f23" | "f24" => 170 + name[1..].parse::<u32>().unwrap(),
            "f11" => 87,
            "f12" => 88,
            _ if name.len() == 1 => [
                ("1234567890-=", 2),
                ("qwertyuiop[]", 16),
                ("asdfghjkl;'`", 30),
                ("zxcvbnm,./", 44),
                ("\\", 43),
            ]
            .iter()
            .find_map(|(row, start)| row.find(name).map(|i| start + i as u32))?,
            _ => name
                .strip_prefix('f')
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| (1..=10).contains(n))
                .map(|n| n + 58)
                .or_else(|| {
                    name.strip_prefix("code")
                        .and_then(|n| n.parse().ok())
                        .filter(|n| *n < 768)
                })?,
        };
        Some(Self { modifiers, key })
    }
}

mod app;
pub use app::{App, Effects, command_words};
#[derive(PartialEq, Eq)]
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

#[derive(Default)]
pub struct Keys {
    overrides: BTreeMap<Combo, Option<Action>>,
    pub pass: Vec<PassRule>,
    pass_modes: Vec<(Combo, bool)>,
}

impl Keys {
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

#[derive(Default)]
pub struct Config {
    pub peak_nits: Option<f64>,
    pub min_nits: Option<f64>,
    pub reference_white: Option<u16>,
    gaps: Gaps,
    pub window: Effects,
    pub apps: Vec<App>,
    pub layouts: Vec<Layout>,
    pub keys: Keys,
    pub panel: bool,
    pub wallpaper: Option<Vec<String>>,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
}

fn action(args: &[&str]) -> Option<Action> {
    Some(match args {
        ["terminal"] => Action::Terminal,
        ["panel", "clock"] => Action::PanelClock,
        ["panel", "status"] => Action::PanelStatus,
        ["launcher"] => Action::Launcher,
        ["float"] => Action::Float,
        ["fullscreen"] => Action::Fullscreen,
        ["exit"] => Action::Exit,
        ["close"] => Action::Close,
        ["layout", dir @ ("next" | "prev")] => Action::CycleLayout {
            forward: *dir == "next",
        },
        [op @ ("focus" | "move"), dir] => {
            let d = match *dir {
                "left" => Direction::Left,
                "right" => Direction::Right,
                "up" => Direction::Up,
                "down" => Direction::Down,
                _ => return None,
            };
            if *op == "focus" {
                Action::Focus(d)
            } else {
                Action::Swap(d)
            }
        }
        [op @ ("workspace" | "send"), n] => {
            let i = n.parse::<usize>().ok().filter(|n| (1..=10).contains(n))? - 1;
            if *op == "send" {
                Action::Send(i)
            } else {
                Action::Workspace(i)
            }
        }
        _ => return None,
    })
}

mod parser;
pub use parser::Diagnostic;
pub const DEFAULT_CONFIG: &str = concat!(
    include_str!("config/default-layouts.conf"),
    include_str!("config/default.conf")
);
impl Config {
    pub fn parse(source: &str, modifier: u32) -> Result<Self, Vec<Diagnostic>> {
        let mut config = parser::parse(source, modifier)?;
        if config.layouts.is_empty() {
            config.layouts =
                parser::parse(include_str!("config/default-layouts.conf"), modifier)?.layouts;
        }
        for layout in &mut config.layouts {
            layout.gaps.inner = layout.gaps.inner.or(config.gaps.inner);
            layout.gaps.outer = layout.gaps.outer.or(config.gaps.outer);
        }
        config.terminal.get_or_insert_with(|| "foot".into());
        config.launcher.get_or_insert_with(|| "lookapp".into());
        config.keys.index_pass_rules();
        Ok(config)
    }
}
