//! `focus-indicator` and `focus-indicator-style` parse, default and report errors.

use wm_core::config::{Config, DEFAULT_CONFIG, FocusIndicator, IndicatorMode, IndicatorStyle};

const MODIFIER: u32 = 1 << 6;

fn parse(text: &str) -> Result<FocusIndicator, usize> {
    Config::parse(text, MODIFIER)
        .map(|config| config.focus_indicator)
        .map_err(|errors| errors.len())
}

#[test]
fn defaults_to_context_aware_outline() {
    let indicator = parse(DEFAULT_CONFIG).unwrap();

    assert_eq!(indicator.mode, IndicatorMode::ContextAware);
    assert_eq!(indicator.style, IndicatorStyle::Outline);
}

#[test]
fn reads_each_mode_and_style() {
    for (text, mode) in [
        ("context", IndicatorMode::ContextAware),
        ("@default", IndicatorMode::ContextAware),
        ("always", IndicatorMode::Always),
        ("off", IndicatorMode::Disabled),
    ] {
        let source = format!("focus-indicator = {text}\n");
        assert_eq!(parse(&source).unwrap().mode, mode, "{text}");
    }

    let handle = parse("focus-indicator-style = handle\n").unwrap();
    assert_eq!(handle.style, IndicatorStyle::Handle);
}

#[test]
fn rejects_unknown_values() {
    assert_eq!(parse("focus-indicator = sometimes\n"), Err(1));
    assert_eq!(parse("focus-indicator-style = ring\n"), Err(1));
}
