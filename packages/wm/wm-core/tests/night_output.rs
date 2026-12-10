//! Night light set in the `output` block survives later named output blocks.

use wm_core::config::Config;

const MODIFIER: wm_core::keymap::Mods = wm_core::keymap::Mods::SUPER;

fn kelvin(extra: &str) -> Option<u16> {
    let text = format!("output {{\n    night-temperature = 3400\n}}\n{extra}");

    Config::parse(&text, MODIFIER)
        .expect("config parses")
        .color
        .night
        .map(|night| night.kelvin)
}

#[test]
fn night_light_applies_without_named_output() {
    assert_eq!(kelvin(""), Some(3400));
}

#[test]
fn named_output_block_keeps_night_light() {
    assert_eq!(kelvin("output WM-1 {\n    scale = 2\n}\n"), Some(3400));
}
