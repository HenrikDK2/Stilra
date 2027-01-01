use wm_settings::config::{App, Effects, Outline};

/// How the loaded config makes windows look, and its app rules.
#[derive(Default)]
pub struct Style {
    pub effects: Effects,
    pub theme: stilra_config::Theme,
    pub outline: Outline,
    pub apps: Vec<App>,
}
