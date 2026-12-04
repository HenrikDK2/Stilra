use crate::theme::Theme;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub fn path() -> Result<Option<PathBuf>, &'static str> {
    let mut args = env::args_os().skip(1);

    match args.next() {
        None => Ok(env::var_os("XDG_CONFIG_HOME")
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(p).join("wm/config"))),
        Some(flag) if flag == "--config" => {
            let path = args.next().ok_or("missing config file")?;

            if args.next().is_some() {
                return Err("unexpected argument");
            }

            Ok(Some(path.into()))
        }
        _ => Err("usage: panel [--config FILE]"),
    }
}

#[derive(PartialEq)]
pub struct Config {
    pub theme: Theme,
    pub dock: Vec<String>,
    pub icon_theme: String,
    pub font: String,
    pub mono: String,
    pub clock12: bool,
    pub iso: bool,
}

fn color(value: &str) -> Option<u32> {
    let hex = value.trim_start().strip_prefix('#')?;
    let s = hex.split('#').next()?.trim_end();

    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    let n = u32::from_str_radix(s, 16).ok()?;

    match s.len() {
        6 => Some(n << 8 | 255),
        8 => Some(n),
        _ => None,
    }
}

pub fn load(path: Option<&Path>) -> Config {
    let source = path
        .and_then(|p| match fs::read_to_string(p) {
            Ok(s) => Some(s),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("panel: {}: {e}", p.display())
                }

                None
            }
        })
        .unwrap_or_default();
    let mut config = Config {
        theme: Theme::base(false),
        dock: "foot firefox nautilus editor chat music settings"
            .split_whitespace()
            .map(str::to_owned)
            .collect(),
        icon_theme: shared_icons::DEFAULT_THEME.into(),
        font: "Noto Sans".into(),
        mono: "Noto Sans Mono".into(),
        clock12: false,
        iso: true,
    };

    let mut blocks = Vec::new();
    let mut overrides = Vec::new();

    for (i, line) in source.lines().enumerate() {
        let trimmed = line.split('#').next().unwrap_or("").trim();

        if let Some(name) = trimmed.strip_suffix('{') {
            blocks.push(name.trim());
            continue;
        }

        if trimmed == "}" {
            blocks.pop();
            continue;
        }

        if !matches!(blocks.as_slice(), ["panel"] | ["theme"]) || trimmed.is_empty() {
            continue;
        }

        let warn = || eprintln!("panel: line {}: invalid setting: {}", i + 1, line.trim());
        let Some((key, value)) = line.split_once('=') else {
            warn();
            continue;
        };

        let key = key.trim();

        if blocks == ["theme"] {
            if let Some(n) = color(value) {
                overrides.push((key, n, i + 1))
            } else {
                warn()
            }

            continue;
        }

        let v = value.split('#').next().unwrap_or("").trim();

        match (key, v) {
            ("theme", "dark" | "light") => config.theme = Theme::base(v == "light"),
            ("font", v) if !v.is_empty() => config.font = v.into(),
            ("mono", v) if !v.is_empty() => config.mono = v.into(),
            ("clock", "12h" | "24h") => config.clock12 = v == "12h",
            ("week", "iso" | "none") => config.iso = v == "iso",
            ("icon-theme", v) if !v.is_empty() => config.icon_theme = v.into(),
            ("dock", v) if !v.is_empty() => {
                config.dock = v.split_whitespace().map(str::to_owned).collect()
            }
            _ => warn(),
        }
    }

    let explicit_active = overrides.iter().any(|(k, _, _)| *k == "ws-active");

    for (k, v, line) in overrides {
        if k == "accent" && !explicit_active {
            config.theme.active = v
        }

        if !config.theme.set(k, v) {
            eprintln!("panel: line {line}: unknown theme token {k}")
        }
    }

    config
}
