//! `reference-white` accepts nits, `auto` and `@default`; unset means `auto`.

use wm_core::config::{Config, DEFAULT_CONFIG};

const MODIFIER: u32 = 1 << 6;

fn white(value: &str) -> Result<Option<u16>, usize> {
    let line = "reference-white = @default";
    assert!(DEFAULT_CONFIG.contains(line));
    let text = DEFAULT_CONFIG.replace(line, &format!("reference-white = {value}"));

    Config::parse(&text, MODIFIER)
        .map(|config| config.color.reference_white)
        .map_err(|errors| errors.len())
}

#[test]
fn rejects_out_of_range_nits() {
    assert!(white("20").is_err());
    assert!(white("bright").is_err());
}
