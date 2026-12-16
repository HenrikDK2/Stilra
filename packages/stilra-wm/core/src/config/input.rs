//! Per-device input settings from `input <pattern>` blocks.

use super::app::matches;
use stilra_input::{Profile, ScrollMethod, Settings};

/// Key repeat when no block sets it: keys per second, delay in milliseconds.
pub const DEFAULT_REPEAT: (u32, u32) = (25, 600);

/// Settings one `input` block sets for devices whose name matches `pattern`.
#[derive(Default, Clone)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct InputRule {
    /// Lowercase wildcard pattern for the device name.
    pub pattern: String,
    pub profile: Option<Profile>,
    pub speed: Option<f64>,
    pub natural_scroll: Option<bool>,
    pub tap: Option<bool>,
    pub tap_drag: Option<bool>,
    pub drag_lock: Option<bool>,
    pub thumb_detection: Option<bool>,
    pub button_areas: Option<bool>,
    pub left_handed: Option<bool>,
    pub scroll_method: Option<ScrollMethod>,
    pub disable_while_typing: Option<bool>,
    /// Keys per second.
    pub repeat_rate: Option<u32>,
    /// Milliseconds before repeat starts.
    pub repeat_delay: Option<u32>,
    /// Connector name for absolute input.
    pub output: Option<String>,
}

impl InputRule {
    fn apply(&self, settings: &mut Settings) {
        settings.profile = self.profile.unwrap_or(settings.profile);
        settings.speed = self.speed.unwrap_or(settings.speed);
        settings.scroll.natural = self.natural_scroll.unwrap_or(settings.scroll.natural);
        settings.scroll.method = self.scroll_method.unwrap_or(settings.scroll.method);
        settings.tap = self.tap.unwrap_or(settings.tap);
        settings.tap_drag = self.tap_drag.unwrap_or(settings.tap_drag);
        settings.drag_lock = self.drag_lock.unwrap_or(settings.drag_lock);
        settings.thumb_detection = self.thumb_detection.unwrap_or(settings.thumb_detection);
        settings.button_areas = self.button_areas.unwrap_or(settings.button_areas);
        settings.left_handed = self.left_handed.unwrap_or(settings.left_handed);
        settings.disable_while_typing = self
            .disable_while_typing
            .unwrap_or(settings.disable_while_typing);
    }
}

/// Applies every rule matching device `name` over `base`; later rules win.
pub fn resolve(rules: &[InputRule], name: &str, base: Settings) -> Settings {
    let name = name.to_ascii_lowercase();
    let mut settings = base;

    for rule in rules.iter().filter(|rule| matches(&rule.pattern, &name)) {
        rule.apply(&mut settings);
    }

    settings
}

/// Key repeat of the seat keyboard: the last block that sets each value wins.
pub fn repeat(rules: &[InputRule]) -> (u32, u32) {
    let rate = rules.iter().rev().find_map(|rule| rule.repeat_rate);
    let delay = rules.iter().rev().find_map(|rule| rule.repeat_delay);

    (
        rate.unwrap_or(DEFAULT_REPEAT.0),
        delay.unwrap_or(DEFAULT_REPEAT.1),
    )
}

/// Resolves the connector for a device whose name has been lowercased.
pub fn output(rules: &[InputRule], name: &str) -> Option<String> {
    rules
        .iter()
        .rev()
        .filter(|rule| matches(&rule.pattern, name))
        .find_map(|rule| rule.output.clone())
}

/// How a horizontal swipe is handled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwipeAction {
    Workspace,
    #[default]
    Client,
    Ignore,
    Run(crate::action::Action),
}
