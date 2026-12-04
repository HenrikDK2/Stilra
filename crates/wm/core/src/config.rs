use crate::{
    action::{Action, Direction},
    keymap::{self, ALT, SHIFT, SUPER},
    layout::{BUILT_INS, Layout},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Combo {
    pub modifiers: u32,
    pub key: u32,
}

impl Combo {
    fn parse(text: &str, binding_mod: u32) -> Result<Self, String> {
        let lower = text.to_ascii_lowercase();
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
                _ => return Err(format!("unknown modifier '{part}'")),
            };
            if modifiers & bit != 0 {
                return Err("duplicate modifier".into());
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
            .find_map(|(row, start)| row.find(name).map(|i| start + i as u32))
            .ok_or_else(|| format!("unknown key '{name}'"))?,
            _ => name
                .strip_prefix('f')
                .and_then(|n| n.parse::<u32>().ok())
                .filter(|n| (1..=10).contains(n))
                .map(|n| n + 58)
                .or_else(|| {
                    name.strip_prefix("code")
                        .and_then(|n| n.parse().ok())
                        .filter(|n| *n < 768)
                })
                .ok_or_else(|| format!("unknown key '{name}'"))?,
        };
        Ok(Self { modifiers, key })
    }
}

pub struct PassRule {
    pub combo: Combo,
    pub exclusive: bool,
    literal: String,
    leading: bool,
    trailing: bool,
}
impl PassRule {
    pub fn matches(&self, app_id_or_class: &str) -> bool {
        match (self.leading, self.trailing) {
            (false, false) => app_id_or_class == self.literal,
            (true, false) => app_id_or_class.ends_with(&self.literal),
            (false, true) => app_id_or_class.starts_with(&self.literal),
            (true, true) => app_id_or_class.contains(&self.literal),
        }
    }
}

#[derive(Default)]
pub struct Keys {
    overrides: BTreeMap<Combo, Option<Action>>,
    pub pass: Vec<PassRule>,
}
impl Keys {
    pub fn action(&self, binding_mod: u32, combo: Combo) -> Option<Action> {
        self.overrides
            .get(&combo)
            .copied()
            .unwrap_or_else(|| keymap::lookup(binding_mod, combo.modifiers, combo.key))
    }
}
#[derive(Default)]
pub struct Config {
    pub layouts: Vec<Layout>,
    pub keys: Keys,
    pub terminal: Option<String>,
    pub launcher: Option<String>,
}
type Directive = fn(&mut Config, &[&str], u32) -> Result<(), String>;
const DIRECTIVES: &[(&str, Directive)] = &[
    ("layout", |c, a, _| {
        c.layouts.push(Layout::parse_line(&a.join(" "))?);
        Ok(())
    }),
    ("terminal", |c, a, _| {
        c.terminal = Some(command(a)?);
        Ok(())
    }),
    ("launcher", |c, a, _| {
        c.launcher = Some(command(a)?);
        Ok(())
    }),
    ("bind", |c, a, m| {
        let [_, combo, args @ ..] = a else {
            return Err("expected combo and action".into());
        };
        c.keys
            .overrides
            .insert(Combo::parse(combo, m)?, Some(action(args)?));
        Ok(())
    }),
    ("unbind", |c, a, m| {
        let [_, combo] = a else {
            return Err("expected one combo".into());
        };
        c.keys.overrides.insert(Combo::parse(combo, m)?, None);
        Ok(())
    }),
    ("pass", |c, a, m| {
        let [_, combo, "to", pattern, options @ ..] = a else {
            return Err("expected combo to pattern [exclusive]".into());
        };
        if !matches!(options, [] | ["exclusive"]) {
            return Err("expected exclusive".into());
        }
        let literal = pattern.strip_prefix('*').unwrap_or(pattern);
        let literal = literal.strip_suffix('*').unwrap_or(literal);
        if literal.contains('*') {
            return Err("wildcards must be at the ends".into());
        }
        c.keys.pass.push(PassRule {
            combo: Combo::parse(combo, m)?,
            exclusive: !options.is_empty(),
            literal: literal.into(),
            leading: pattern.starts_with('*'),
            trailing: pattern.ends_with('*'),
        });
        Ok(())
    }),
];
fn command(args: &[&str]) -> Result<String, String> {
    if args.len() < 2 {
        return Err("expected command".into());
    }
    Ok(args[1..].join(" "))
}
fn action(args: &[&str]) -> Result<Action, String> {
    Ok(match args {
        ["terminal"] => Action::Terminal,
        ["launcher"] => Action::Launcher,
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
                _ => return Err("invalid direction".into()),
            };
            if *op == "focus" {
                Action::Focus(d)
            } else {
                Action::Swap(d)
            }
        }
        [op @ ("workspace" | "send"), n] => {
            let i = n
                .parse::<usize>()
                .ok()
                .filter(|n| (1..=10).contains(n))
                .ok_or("expected workspace 1..10")?
                - 1;
            if *op == "send" {
                Action::Send(i)
            } else {
                Action::Workspace(i)
            }
        }
        _ => return Err("unknown action or invalid arguments".into()),
    })
}
impl Config {
    pub fn parse(source: &str, binding_mod: u32) -> Result<Self, String> {
        let mut c = Self::default();
        for (i, line) in source.lines().enumerate() {
            let words: Vec<_> = line.split('#').next().unwrap().split_whitespace().collect();
            let Some(name) = words.first() else { continue };
            DIRECTIVES
                .iter()
                .find(|(n, _)| n == name)
                .ok_or_else(|| format!("unknown directive '{name}'"))
                .and_then(|(_, parse)| parse(&mut c, &words, binding_mod))
                .map_err(|why| format!("{}: {why}", i + 1))?;
        }
        if c.layouts.is_empty() {
            c.layouts = Layout::parse(BUILT_INS)?;
        }
        Ok(c)
    }
}
