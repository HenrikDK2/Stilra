use std::{
    env, fs,
    path::{Path, PathBuf},
};

use stilra_config::{Alpha, Color, block_header, default_path, uncomment, uncomment_color_value};
use stilra_ui::{
    Text, Theme,
    look::{DEFAULT_FONT, DEFAULT_MONO},
    theme::Token,
};

impl crate::State {
    /// Applies a reloaded config: icon theme, fonts, then per-screen damage.
    pub(crate) fn apply_config(&mut self, content: &mut crate::Content, next: Config) {
        content.use_icon_theme(&next.icon_theme);

        if next == content.config {
            return;
        }

        if next.font != content.config.font || next.mono != content.config.mono {
            content.text = Text::new(&next.font, &next.mono);
        }

        for (_, screen) in self.screens.iter_mut() {
            screen.reload(&next, &content.config)
        }

        self.desktop.changed |= next.dock != content.config.dock;
        content.services.toast_dirty = true;
        content.config = next;
    }
}

const DEFAULT: &str = include_str!("default.conf");

pub fn explicit_path() -> Result<Option<PathBuf>, &'static str> {
    let mut args = env::args_os().skip(1);

    match args.next() {
        None => Ok(None),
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

pub fn startup(explicit: Option<&Path>) -> (Option<PathBuf>, Config) {
    let path = explicit.map(Path::to_path_buf).or_else(default_path);
    let source = stilra_config::load_block(explicit, "panel", DEFAULT)
        .and_then(|_| stilra_ui::Look::load_theme(path.as_deref()))
        .unwrap_or_else(|error| {
            eprintln!("panel: cannot load defaults: {error}");

            path.as_deref()
                .and_then(|path| fs::read_to_string(path).ok())
                .unwrap_or_else(|| DEFAULT.to_owned())
        });

    (path, parse(&source))
}

#[derive(PartialEq)]
pub struct Config {
    pub theme: Theme,
    /// Bookmarked app IDs; `None` bookmarks the installed defaults.
    pub dock: Option<Vec<String>>,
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
        .unwrap_or_else(|| DEFAULT.to_owned());

    parse(&source)
}

fn parse(source: &str) -> Config {
    let mut config = Config {
        theme: Theme::base(false),
        dock: None,
        icon_theme: stilra_icons::DEFAULT_THEME.into(),
        font: DEFAULT_FONT.into(),
        mono: DEFAULT_MONO.into(),
        clock12: false,
        iso: true,
    };

    let mut blocks = Vec::new();
    let mut overrides = Vec::new();

    let lines = DEFAULT
        .lines()
        .enumerate()
        .chain(source.lines().enumerate());

    for (i, line) in lines {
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
            if v == "@default" {
                continue;
            }

            if let Some(color) = Color::parse(v, Alpha::Optional) {
                overrides.push(Token {
                    key,
                    rgba: color.as_rgba(),
                    line: i + 1,
                })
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
            // The compositor reads `enabled`; the panel is already running.
            ("enabled", "yes" | "no" | "@default") => {}
            ("icon-theme", v) if !v.is_empty() => config.icon_theme = v.into(),
            ("dock", "@default") => config.dock = None,
            ("dock", "\"\"") => config.dock = Some(Vec::new()),
            ("dock", v) => config.dock = Some(v.split_whitespace().map(str::to_owned).collect()),
            _ => warn(),
        }
    }

    for unknown in config.theme.apply(&overrides) {
        eprintln!(
            "panel: line {}: unknown theme token {}",
            unknown.line, unknown.key
        )
    }

    config
}
