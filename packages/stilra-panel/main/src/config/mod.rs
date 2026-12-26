use std::{
    env,
    path::{Path, PathBuf},
};

use stilra_config::{
    MonitorChoice, default_path,
    look::{DEFAULT_FONT, DEFAULT_MONO},
    visit_entries,
};

use stilra_ui::{Text, Theme};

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

        content
            .services
            .set_mic_cue(next.mic_mute_sound == MicSound::On);

        if next.tray != content.config.tray {
            content.services.set_tray(next.tray);
        }

        content.config = next;
    }
}

const DEFAULT: &str = include_str!("default.conf");

pub fn explicit_path() -> Result<Option<PathBuf>, &'static str> {
    stilra_config::config_flag(
        env::args_os().skip(1),
        "usage: stilra-panel [--config FILE]",
    )
}

pub fn startup(explicit: Option<&Path>) -> (Option<PathBuf>, Config) {
    let path = explicit.map(Path::to_path_buf).or_else(default_path);
    let source = stilra_config::load_block(explicit, "panel", DEFAULT)
        .and_then(|_| stilra_config::Look::load_theme(path.as_deref()))
        .unwrap_or_else(|error| {
            stilra_log::warn!("config", "panel: cannot load defaults: {error}");

            path.as_deref()
                .and_then(|path| stilra_config::read_to_string(path).ok())
                .unwrap_or_else(|| DEFAULT.to_owned())
        });

    let config = parse(&source);

    (path, config)
}

#[derive(PartialEq)]
pub struct Config {
    pub theme: Theme,
    /// Bookmarked app IDs; `None` bookmarks the installed defaults.
    pub dock: Option<Vec<String>>,
    pub dock_motion: DockMotion,
    pub icon_theme: String,
    pub tray: bool,
    /// Play a sound when the microphone is muted or unmuted from the panel.
    pub mic_mute_sound: MicSound,
    pub tray_hidden: Vec<String>,
    pub tray_order: Vec<String>,
    /// Monitors with a panel.
    pub outputs: MonitorChoice,
    pub font: String,
    pub mono: String,
    pub clock12: bool,
    pub iso: bool,
}

/// Whether a microphone toggle plays a sound.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum MicSound {
    On,
    Off,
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

pub fn load(path: Option<&Path>) -> Config {
    let source = path
        .and_then(|p| match stilra_config::read_to_string(p) {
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
        theme: stilra_config::theme::parse(source, "panel"),
        dock: None,
        dock_motion: DockMotion::Animate,
        icon_theme: stilra_icons::DEFAULT_THEME.into(),
        tray: true,
        mic_mute_sound: MicSound::On,
        tray_hidden: Vec::new(),
        tray_order: Vec::new(),
        outputs: MonitorChoice::All,
        font: DEFAULT_FONT.into(),
        mono: DEFAULT_MONO.into(),
        clock12: false,
        iso: true,
    };

    let mut apply = |blocks: &[&str], entry: stilra_config::Word<'_>| {
        if blocks != ["panel"] {
            match (blocks, entry.setting()) {
                ([], Some(("animations", "off"))) | (["animations"], Some(("enabled", "no"))) => {
                    config.dock_motion = DockMotion::Immediate;
                }
                ([], Some(("animations", "on"))) | (["animations"], Some(("enabled", "yes"))) => {
                    config.dock_motion = DockMotion::Animate;
                }
                _ => {}
            }
            return;
        }

        let warn = || {
            stilra_log::warn!(
                "config",
                "panel: line {}: invalid setting: {}",
                entry.line.number,
                entry.line.source.trim()
            )
        };

        let Some((key, v)) = entry.setting() else {
            warn();
            return;
        };

        match (key, v) {
            ("do-not-disturb", _) => {}
            ("font", v) if !v.is_empty() => config.font = v.into(),
            ("mono", v) if !v.is_empty() => config.mono = v.into(),
            ("clock", "12h" | "24h") => config.clock12 = v == "12h",
            ("week", "iso" | "none") => config.iso = v == "iso",
            // The compositor reads `enabled`; the panel is already running.
            ("enabled", "yes" | "no" | "@default") => {}
            ("icon-theme", v) if !v.is_empty() => config.icon_theme = v.into(),
            ("tray", "yes" | "no") => config.tray = v == "yes",
            ("mic-mute-sound", "yes" | "no" | "true" | "false") => {
                config.mic_mute_sound = if matches!(v, "yes" | "true") {
                    MicSound::On
                } else {
                    MicSound::Off
                };
            }
            ("tray-hidden", v) => config.tray_hidden = tray_ids(v),
            ("tray-order", v) => config.tray_order = tray_ids(v),
            ("outputs", "@default") => config.outputs = MonitorChoice::All,
            ("outputs", v) => match MonitorChoice::parse(v) {
                Ok(outputs) => config.outputs = outputs,
                Err(_) => warn(),
            },
            ("dock", "@default") => config.dock = None,
            ("dock", "\"\"") => config.dock = Some(Vec::new()),
            ("dock", v) => config.dock = Some(v.split_whitespace().map(str::to_owned).collect()),
            _ => warn(),
        }
    };
    visit_entries(DEFAULT, &mut apply);
    visit_entries(source, apply);

    config
}

fn tray_ids(value: &str) -> Vec<String> {
    value
        .trim_matches('"')
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn panel_overrides_ignore_nested_entries_and_keep_source_order() {
    let source = "panel {\n tray = no\n clock = 12h\n other {\n clock = 24h\n }\n}\npanel {\n tray = yes\n font = Inter # chosen\n}";
    let parsed = parse(source);
    assert!(parsed.tray && parsed.clock12);
    assert_eq!(parsed.font, "Inter");
}

#[test]
fn dock_motion_respects_both_spellings_in_source_order() {
    let source = "animations = off\nanimations {\n enabled = yes\n}";
    assert!(parse("animations = off").dock_motion == DockMotion::Immediate);
    assert!(parse(source).dock_motion == DockMotion::Animate);
    assert!(parse("animations {\n enabled = no\n}").dock_motion == DockMotion::Immediate);
}

#[cfg(test)]
pub(crate) fn test_config() -> Config {
    parse("")
}
