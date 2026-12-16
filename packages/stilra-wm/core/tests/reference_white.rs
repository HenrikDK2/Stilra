//! `reference-white` accepts nits, `auto` and `@default`; unset means `auto`.

use wm_core::config::{Config, DEFAULT_CONFIG};

const MODIFIER: wm_core::keymap::Mods = wm_core::keymap::Mods::SUPER;

fn white(value: &str) -> Result<Option<u16>, usize> {
    let text = format!("{DEFAULT_CONFIG}\noutput {{\n    reference-white = {value}\n}}\n");

    Config::parse(&text, MODIFIER)
        .map(|config| config.color.reference_white)
        .map_err(|errors| errors.len())
}

#[test]
fn rejects_out_of_range_nits() {
    assert!(white("20").is_err());
    assert!(white("bright").is_err());
}
