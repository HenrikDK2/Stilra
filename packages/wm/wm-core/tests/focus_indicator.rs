//! `focus-indicator` and `focus-indicator-style` parse, default and report errors.

use wm_core::config::{Config, FocusIndicator};

const MODIFIER: wm_core::keymap::Mods = wm_core::keymap::Mods::SUPER;

fn parse(text: &str) -> Result<FocusIndicator, usize> {
    Config::parse(text, MODIFIER)
        .map(|config| config.focus_indicator)
        .map_err(|errors| errors.len())
}

#[test]
fn rejects_unknown_values() {
    assert_eq!(parse("focus-indicator = sometimes\n"), Err(1));
    assert_eq!(parse("focus-indicator-style = ring\n"), Err(1));
}
