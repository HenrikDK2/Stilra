use std::{
    env, fs,
    path::{Path, PathBuf},
};

use stilra_config::{block_header, default_path, uncomment};
use stilra_ui::{
    Text, Theme,
    look::{DEFAULT_FONT, DEFAULT_MONO},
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
            self.field_text = Some(Text::new(&next.font, &next.mono));
        }

        for (_, screen) in self.screens.iter_mut() {
            screen.reload(&next, &content.config)
        }

        self.desktop.changed |= next.dock != content.config.dock;

        if next.tray != content.config.tray {
            content.services.set_tray(next.tray);
        }

        if next.do_not_disturb != content.config.do_not_disturb {
            content
                .services
                .media
                .set_dnd(next.do_not_disturb.enabled());
        }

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
    let source_path = path.as_deref().map(read_path);
    let source = stilra_config::load_block(explicit.and(source_path.as_deref()), "panel", DEFAULT)
        .and_then(|_| stilra_ui::Look::load_theme(source_path.as_deref()))
        .unwrap_or_else(|error| {
            stilra_log::warn!("config", "panel: cannot load defaults: {error}");

            source_path
                .as_deref()
                .and_then(|path| fs::read_to_string(path).ok())
                .unwrap_or_else(|| DEFAULT.to_owned())
        });

    let config = parse(&source);

    (path, config)
}

fn read_path(path: &Path) -> std::borrow::Cow<'_, Path> {
    let target = stilra_config::edit_path(path);
    let metadata = target.symlink_metadata();

    if matches!(metadata, Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
        return std::borrow::Cow::Borrowed(path);
    }

    target
}

#[derive(PartialEq)]
pub struct Config {
    pub theme: Theme,
    /// Bookmarked app IDs; `None` bookmarks the installed defaults.
    pub dock: Option<Vec<String>>,
    pub dock_motion: DockMotion,
    pub icon_theme: String,
    pub tray: bool,
    pub do_not_disturb: DoNotDisturb,
    pub tray_hidden: Vec<String>,
    pub font: String,
    pub mono: String,
    pub clock12: bool,
    pub iso: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DockMotion {
    Animate,
    Immediate,
}

impl DockMotion {
    /// Applies the panel's configured motion preference to its frame clock.
    pub fn pointer_sample(self, motion: &stilra_app::pointer::Motion, now: u64) -> u64 {
        match self {
            Self::Animate => motion.sample(now),
            Self::Immediate => u64::MAX,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum DoNotDisturb {
    Off,
    On,
}

impl DoNotDisturb {
    pub fn enabled(self) -> bool {
        self == Self::On
    }

    pub fn pending(content: &crate::Content) -> bool {
        content.services.media.notifications().dnd() != content.config.do_not_disturb.enabled()
    }

    pub fn save(path: Option<&Path>, content: &mut crate::Content) {
        if let Some(path) = path
            && Self::pending(content)
        {
            let (value, setting) = if content.services.media.notifications().dnd() {
                ("yes", Self::On)
            } else {
                ("no", Self::Off)
            };
            let result = stilra_config::edit_file(path, "panel", &[("do-not-disturb", value)]);

            if let Err(error) = result {
                stilra_log::warn!("config", "panel: could not save Do Not Disturb: {error}");
            }

            content.config.do_not_disturb = setting;
        }
    }
}

pub fn load(path: Option<&Path>) -> Config {
    let source = path
        .and_then(|p| match fs::read_to_string(read_path(p)) {
            Ok(s) => Some(s),
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    stilra_log::warn!("config", "panel: {}: {e}", p.display())
                }

                None
            }
        })
        .unwrap_or_else(|| DEFAULT.to_owned());

    parse(&source)
}

fn parse(source: &str) -> Config {
    let mut config = Config {
        theme: Theme::parse(source, "panel"),
        dock: None,
        dock_motion: if stilra_config::block_settings(DEFAULT, "animations")
            .chain(stilra_config::block_settings(source, "animations"))
            .filter(|(key, _)| *key == "enabled")
            .last()
            .is_some_and(|(_, value)| value == "no")
        {
            DockMotion::Immediate
        } else {
            DockMotion::Animate
        },
        icon_theme: stilra_icons::DEFAULT_THEME.into(),
        tray: true,
        do_not_disturb: DoNotDisturb::Off,
        tray_hidden: Vec::new(),
        font: DEFAULT_FONT.into(),
        mono: DEFAULT_MONO.into(),
        clock12: false,
        iso: true,
    };

    let mut blocks = Vec::new();

    let lines = DEFAULT
        .lines()
        .enumerate()
        .chain(source.lines().enumerate());

    for (i, line) in lines {
        let text = uncomment(line).trim();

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

        if blocks != ["panel"] || text.is_empty() {
            continue;
        }

        let warn = || {
            stilra_log::warn!(
                "config",
                "panel: line {}: invalid setting: {}",
                i + 1,
                line.trim()
            )
        };

        let Some((key, value)) = text.split_once('=') else {
            warn();
            continue;
        };

        let key = key.trim();
        let v = value.trim();

        match (key, v) {
            ("font", v) if !v.is_empty() => config.font = v.into(),
            ("mono", v) if !v.is_empty() => config.mono = v.into(),
            ("clock", "12h" | "24h") => config.clock12 = v == "12h",
            ("week", "iso" | "none") => config.iso = v == "iso",
            // The compositor reads `enabled`; the panel is already running.
            ("enabled", "yes" | "no" | "@default") => {}
            ("icon-theme", v) if !v.is_empty() => config.icon_theme = v.into(),
            ("tray", "yes" | "no") => config.tray = v == "yes",
            ("do-not-disturb", "no") => config.do_not_disturb = DoNotDisturb::Off,
            ("do-not-disturb", "yes") => config.do_not_disturb = DoNotDisturb::On,
            ("tray-hidden", v) => {
                config.tray_hidden = v
                    .trim_matches('"')
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
            }
            ("dock", "@default") => config.dock = None,
            ("dock", "\"\"") => config.dock = Some(Vec::new()),
            ("dock", v) => config.dock = Some(v.split_whitespace().map(str::to_owned).collect()),
            _ => warn(),
        }
    }

    config
}
