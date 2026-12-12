//! Per-app rules: wildcard matching, placement, autostart, and window effects.

use std::time::Duration;

/// Window effects: opacity and frost in percent, blur radius in pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub struct Effects {
    pub opacity: u8,
    pub blur: u16,
    pub frost: u8,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            opacity: 100,
            blur: 0,
            frost: 0,
        }
    }
}

impl Effects {
    /// Applies every app rule matching `id` in configuration order; later rules win.
    pub fn resolve<'a>(mut self, apps: &[App], window: impl Into<Window<'a>>) -> Self {
        let window = window.into();

        for app in apps.iter().filter(|app| window.matches(&app.pattern)) {
            app.effects.apply(&mut self);
        }

        self
    }
}

impl super::Config {
    /// Disable blur in both default window effects and app overrides.
    pub fn disable_profile_blur(&mut self) {
        self.window.blur = 0;

        for app in &mut self.apps {
            app.effects.blur = Some(0);
        }
    }
}

/// Effects set by one block; `None` keeps the value underneath.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Overrides {
    pub opacity: Option<u8>,
    pub blur: Option<u16>,
    pub frost: Option<u8>,
}

impl Overrides {
    pub fn apply(&self, effects: &mut Effects) {
        effects.opacity = self.opacity.unwrap_or(effects.opacity);
        effects.blur = self.blur.unwrap_or(effects.blur);
        effects.frost = self.frost.unwrap_or(effects.frost);
    }
}

/// Rules from one `app <pattern>` block.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct App {
    pub(super) effects: Overrides,
    pub pattern: String,
    pub start: Option<Vec<String>>,
    pub delay: Duration,
    pub workspace: Option<usize>,
    /// Zero-based reserved tile on the rule's explicit workspace.
    pub(crate) tile_slot: Option<u8>,
    pub silent: bool,
    /// An explicit setting takes precedence over client placement hints.
    pub floating: Option<bool>,
    /// Translate the two thumb buttons for focused keyboard-only recorders.
    pub side_button_keys: Option<bool>,
    /// `share-direct`: policy for a matching executable path or name.
    pub share_direct: Option<super::Direct>,
    /// `panel-control = allow`: an unambiguous executable may send panel requests.
    pub panel_control: Option<bool>,
    /// Allow virtual keyboard and headless virtual pointer input.
    pub virtual_input: Option<bool>,
    /// Allow unfocused clipboard and primary selection management.
    pub clipboard_control: Option<bool>,
    /// Allow the input method to register on this seat.
    pub input_method: Option<bool>,
    /// `share-dmabuf`: portal sessions of frontend app id `pattern` are also offered DmaBuf.
    pub share_dmabuf: Option<bool>,
}

pub(crate) const MAX_TILE_SLOTS: u8 = 32;

/// What `app` rules match a window by: its app id, and its toplevel tag
/// (`xdg_toplevel_tag_v1`) for rules labeled `tag:<name>`.
///
/// ```text
/// use wm_core::config::Window;
///
/// let window = Window { app_id: Some("org.example.Settings"), tag: Some("prefs") };
/// assert!(window.matches("org.example.*"));
/// assert!(window.matches("tag:prefs"));
/// assert!(!window.matches("tag:other"));
/// ```
#[derive(Clone, Copy, Default)]
pub struct Window<'a> {
    pub app_id: Option<&'a str>,
    pub tag: Option<&'a str>,
}

impl Window<'_> {
    /// Whether an `app` block label matches: `tag:<pattern>` the tag, else the app id.
    pub fn matches(&self, label: &str) -> bool {
        match label.strip_prefix("tag:") {
            Some(pattern) => self.tag.is_some_and(|tag| matches(pattern, tag)),
            None => self.app_id.is_some_and(|id| matches(label, id)),
        }
    }
}

impl<'a> From<Option<&'a str>> for Window<'a> {
    fn from(app_id: Option<&'a str>) -> Self {
        Self { app_id, tag: None }
    }
}

impl<'a> From<&'a str> for Window<'a> {
    fn from(app_id: &'a str) -> Self {
        Some(app_id).into()
    }
}

impl App {
    pub fn float_rule<'a>(apps: &[Self], window: impl Into<Window<'a>>) -> Option<bool> {
        let window = window.into();
        apps.iter()
            .rev()
            .filter(|app| window.matches(&app.pattern))
            .find_map(|app| app.floating.or(app.tile_slot.map(|_| false)))
    }

    pub fn placement<'a, 'b>(apps: &'a [Self], window: impl Into<Window<'b>>) -> Option<&'a Self> {
        let window = window.into();

        apps.iter()
            .rev()
            .find(|app| (app.workspace.is_some() || app.silent) && window.matches(&app.pattern))
    }

    /// `share-dmabuf` of the last block matching frontend app id `id` that sets it; default no.
    pub fn share_dmabuf(apps: &[Self], id: &str) -> bool {
        apps.iter()
            .rev()
            .filter(|app| matches(&app.pattern, id))
            .find_map(|app| app.share_dmabuf)
            .unwrap_or(false)
    }
}

/// Matches text such as an app id against a pattern with an optional `*` at either end.
pub(super) fn matches(pattern: &str, id: &str) -> bool {
    let literal = pattern.trim_matches('*');

    match (pattern.starts_with('*'), pattern.ends_with('*')) {
        (false, false) => id == literal,
        (true, false) => id.ends_with(literal),
        (false, true) => id.starts_with(literal),
        (true, true) => id.contains(literal),
    }
}

/// Splits a command line into words. Double quotes group words; `\"` and `\\`
/// escape a quote or backslash.
pub fn command_words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = line.chars().peekable();

    while let Some(character) = chars.next() {
        match character {
            '"' => quoted = !quoted,
            '\\' if matches!(chars.peek(), Some('"' | '\\')) => word.push(chars.next().unwrap()),
            whitespace if whitespace.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }

                continue;
            }
            other => word.push(other),
        }

        // A quote alone also starts a word, so `""` yields an empty word.
        started = true;
    }

    if quoted {
        return Err("Close the double quote.");
    }

    if started {
        words.push(word);
    }

    if words.first().is_none_or(String::is_empty) {
        return Err("Enter a command name.");
    }

    Ok(words)
}
