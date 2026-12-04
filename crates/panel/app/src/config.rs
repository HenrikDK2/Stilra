use crate::theme::Theme;
use shared_config::{Alpha, Color, block_header, uncomment, uncomment_color_value};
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
        let code = if blocks == ["theme"] {
            uncomment_color_value(line)
        } else {
            uncomment(line)
        };
        let text = code.trim();

        if let Some(header) = block_header(text) {
            if !text.ends_with('}') {
                blocks.push(header.trim());
            }

            continue;
        }

        if text == "}" {
            blocks.pop();
            continue;
        }

        if !matches!(blocks.as_slice(), ["panel"] | ["theme"]) || text.is_empty() {
            continue;
        }

        let warn = || eprintln!("panel: line {}: invalid setting: {}", i + 1, line.trim());
        let Some((key, value)) = text.split_once('=') else {
            warn();
            continue;
        };

        let key = key.trim();
        let v = value.trim();

        if blocks == ["theme"] {
            if let Some(color) = Color::parse(v, Alpha::Optional) {
                overrides.push((key, color.rgba(), i + 1))
            } else {
                warn()
            }

            continue;
        }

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
