//! Screen sharing settings: content excluded from every capture.

use super::app;

/// Names of the built-in `exclude <preset> { }` rule sets.
pub(super) const PRESETS: &[&str] = &["password-managers", "notifications"];

/// App ids of the `password-managers` preset.
const PASSWORD_MANAGERS: &[&str] = &[
    "org.keepassxc.KeePassXC",
    "com.bitwarden.desktop",
    "Bitwarden",
    "1Password",
    "org.gnome.World.Secrets",
];

/// Layer-shell namespace of the `notifications` preset.
pub const NOTIFICATIONS_LAYER: &str = "notifications";

/// Settings from the `screenshare { }` block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screenshare {
    /// `direct`; `None` when the config does not set it.
    pub direct: Option<Direct>,
    pub settings: ShareSettings,
    /// Rules in configuration order, presets expanded.
    pub exclude: Vec<ExcludeRule>,
}

/// Stream settings the portal and the stream code read; defaults are the documented ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareSettings {
    /// `max-fps`; 0 is `auto`.
    pub max_fps: u32,
    pub stream_size: StreamSize,
    pub resize: ResizeMode,
    pub remember: Remember,
    /// `keepalive`; 0 is `off`.
    pub keepalive_ms: u32,
    pub hide_notifications: bool,
    pub border: bool,
}

impl Default for ShareSettings {
    fn default() -> Self {
        Self {
            max_fps: 0,
            stream_size: StreamSize::Auto,
            resize: ResizeMode::Fit,
            remember: Remember::Ask,
            keepalive_ms: 0,
            hide_notifications: true,
            border: true,
        }
    }
}

/// Default size of output, region and ultrawide streams.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamSize {
    /// Half above 3840 buffer px source width, else native.
    Auto,
    Native,
    Half,
    /// Fit inside 1920x1080.
    Fhd,
}

/// Default window stream size mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeMode {
    Fit,
    Resize,
}

/// Whether the picker offers the Remember control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remember {
    Ask,
    Never,
}

/// What direct capture clients may do: `screenshare.direct` and the `share-direct` app key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direct {
    Ask,
    Allow,
    Deny,
}

impl Direct {
    /// The mode a config word names.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "ask" => Some(Self::Ask),
            "allow" => Some(Self::Allow),
            "deny" => Some(Self::Deny),
            _ => None,
        }
    }
}

/// One rule from an `exclude` block; a preset expands to several.
#[derive(Clone, Debug, PartialEq)]
pub struct ExcludeRule {
    pub matcher: ExcludeMatch,
    pub mode: ExcludeMode,
    /// Picker label: preset name or match value.
    pub name: String,
}

/// What an exclude rule matches, with an optional `*` at either end of the pattern.
#[derive(Clone, Debug, PartialEq)]
pub enum ExcludeMatch {
    /// Toplevel app id.
    AppId(String),
    /// Toplevel title.
    Title(String),
    /// Layer-shell namespace.
    Layer(String),
}

/// How excluded content is hidden in captured frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ExcludeMode {
    /// Solid fill.
    #[default]
    Mask,
    /// Cosmetic frost; only for app id rules.
    Blur,
}

impl ExcludeRule {
    /// Whether a surface with this toplevel app id / title, or layer namespace, matches.
    /// `layer` is `Some` for layer surfaces, which only layer rules match;
    /// toplevels (`layer` is `None`) only match app id and title rules.
    pub fn matches(&self, app_id: Option<&str>, title: &str, layer: Option<&str>) -> bool {
        match (&self.matcher, layer) {
            (ExcludeMatch::Layer(pattern), Some(namespace)) => app::matches(pattern, namespace),
            (ExcludeMatch::AppId(pattern), None) => {
                app_id.is_some_and(|id| app::matches(pattern, id))
            }
            (ExcludeMatch::Title(pattern), None) => app::matches(pattern, title),
            _ => false,
        }
    }
}

/// Expands a preset name to its rules; `None` for an unknown name.
pub(super) fn preset(name: &str) -> Option<Vec<ExcludeRule>> {
    let matchers = match name {
        "password-managers" => PASSWORD_MANAGERS
            .iter()
            .map(|&id| ExcludeMatch::AppId(id.into()))
            .collect(),
        "notifications" => vec![ExcludeMatch::Layer(NOTIFICATIONS_LAYER.into())],
        _ => return None,
    };

    let rules = matchers
        .into_iter()
        .map(|matcher| ExcludeRule {
            matcher,
            mode: ExcludeMode::Mask,
            name: name.into(),
        })
        .collect();

    Some(rules)
}
