use wm_core::config::{App, Effects, Outline};

/// How the loaded config makes windows look, and its app rules.
#[derive(Default)]
pub(crate) struct Style {
    pub(crate) effects: Effects,
    pub(crate) theme: stilra_config::Theme,
    pub(crate) outline: Outline,
    pub(crate) apps: Vec<App>,
}
