//! `sdr-gamut`: SDR content on HDR outputs takes the panel's native gamut by default.

use wm_core::config::{Config, SdrGamut};

const MODIFIER: wm_core::keymap::Mods = wm_core::keymap::Mods::SUPER;

fn gamut(output: &str) -> SdrGamut {
    let text = format!("output {{\n{output}}}\n");

    Config::parse(&text, MODIFIER)
        .expect("config parses")
        .color
        .gamut
}

#[test]
fn default_sdr_gamut_is_native() {
    assert_eq!(gamut(""), SdrGamut::Native);
}

#[test]
fn sdr_gamut_srgb_stays_selectable() {
    assert_eq!(gamut("    sdr-gamut = srgb\n"), SdrGamut::Srgb);
    assert_eq!(gamut("    sdr-gamut = native\n"), SdrGamut::Native);
}
