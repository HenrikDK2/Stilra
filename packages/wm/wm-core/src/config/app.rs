//! Per-app rules: wildcard matching, placement, autostart, and window effects.

use super::outline::OutlineOverrides;
use std::time::Duration;

/// Window effects: opacity and frost in percent, blur radius in pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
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
    pub fn resolve(mut self, apps: &[App], id: Option<&str>) -> Self {
        if let Some(id) = id {
            for app in apps.iter().filter(|app| matches(&app.pattern, id)) {
                app.effects.apply(&mut self);
            }
        }

        self
    }
}

/// Effects set by one block; `None` keeps the value underneath.
#[derive(Default)]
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
pub struct App {
    pub(super) effects: Overrides,
    pub(super) outline: OutlineOverrides,
    pub pattern: String,
    pub start: Option<Vec<String>>,
    pub delay: Duration,
    pub workspace: Option<usize>,
    pub silent: bool,
    pub floating: bool,
    /// `share-direct`: the mode for direct capture clients whose executable basename is `pattern`.
    pub share_direct: Option<super::Direct>,
    /// `share-dmabuf`: portal sessions of frontend app id `pattern` are also offered DmaBuf.
    pub share_dmabuf: Option<bool>,
}

impl App {
    pub fn floats(apps: &[Self], id: &str) -> bool {
        apps.iter()
            .any(|app| app.floating && matches(&app.pattern, id))
    }

    pub fn placement<'a>(apps: &'a [Self], id: &str) -> Option<&'a Self> {
        apps.iter()
            .rev()
            .find(|app| (app.workspace.is_some() || app.silent) && matches(&app.pattern, id))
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
