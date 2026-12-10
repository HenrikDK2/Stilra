//! `hdr = on|auto|off` on `output { }` and `output NAME { }`; `yes` and `no` stay valid.

use wm_core::config::{Config, HdrMode};

const MODIFIER: wm_core::keymap::Mods = wm_core::keymap::Mods::SUPER;

fn parse(block: &str) -> Result<Config, usize> {
    Config::parse(&format!("{block}\n"), MODIFIER).map_err(|errors| errors.len())
}

fn global(value: &str) -> Result<Option<HdrMode>, usize> {
    parse(&format!("output {{\n hdr = {value}\n}}")).map(|config| config.hdr)
}

fn named(value: &str) -> Result<Option<HdrMode>, usize> {
    parse(&format!("output DP-1 {{\n hdr = {value}\n}}"))
        .map(|config| config.named_output("DP-1").unwrap().hdr)
}

#[test]
fn unset_follows_the_display() {
    assert_eq!(parse("").unwrap().hdr, None);
    assert_eq!(
        parse("output DP-1 {\n scale = 1\n}")
            .unwrap()
            .named_output("DP-1")
            .unwrap()
            .hdr,
        None
    );
}

#[test]
fn three_states_and_aliases_per_output_and_global() {
    for (word, mode) in [
        ("on", HdrMode::On),
        ("yes", HdrMode::On),
        ("auto", HdrMode::Auto),
        ("off", HdrMode::Off),
        ("no", HdrMode::Off),
    ] {
        assert_eq!(global(word), Ok(Some(mode)), "global {word}");
        assert_eq!(named(word), Ok(Some(mode)), "named {word}");
    }
}

#[test]
fn rejects_other_words() {
    for word in ["maybe", "true", "1", "Auto", ""] {
        assert!(global(word).is_err(), "global {word:?}");
        assert!(named(word).is_err(), "named {word:?}");
    }
}
