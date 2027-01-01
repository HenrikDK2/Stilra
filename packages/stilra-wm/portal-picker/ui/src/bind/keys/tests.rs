//! Boundary cases across picker storage, XDG names and wm's physical bindings.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::{Key, capture};
use crate::trigger::Trigger;
use stilra_wlclient::KeyMods;
use wm_core::{config::Combo, keymap::Mods};

fn check(trigger: &str, expected: u32, mods: Mods) {
    let parsed = Trigger::parse(trigger).unwrap();
    let combo = Combo::parse(&parsed.combo, Mods::SUPER)
        .or_else(|| Combo::parse_button(&parsed.combo, Mods::SUPER))
        .unwrap_or_else(|| panic!("refused {trigger} ({})", parsed.combo));
    assert_eq!(combo.key, expected, "{trigger}");
    assert_eq!(combo.modifiers, mods, "{trigger}");
    assert!(!parsed.description.is_empty());
}

#[test]
fn preferred_xkb_aliases_keep_physical_keys() {
    for (name, code) in [
        ("Prior", 104),
        ("Page_Up", 104),
        ("PageUp", 104),
        ("page-up", 104),
        ("Next", 109),
        ("Page_Down", 109),
        ("PageDown", 109),
        ("page-down", 109),
        ("Home", 102),
        ("End", 107),
        ("Insert", 110),
        ("Delete", 111),
        ("KP_Enter", 96),
        ("KP_1", 79),
        ("KP_Next", 81),
        ("KP_Add", 78),
        ("XF86AudioPlay", 164),
        ("F24", 194),
        ("grave", 41),
        ("exclam", 2),
    ] {
        check(name, code, Mods::NONE);
    }
    assert_eq!(Trigger::parse("Next").unwrap().description, "Page Down");
    assert_eq!(Trigger::parse("Prior").unwrap().description, "Page Up");
}

#[test]
fn raw_primary_button_cannot_bypass_click_protection() {
    for code in [272, 273] {
        assert!(Combo::parse(&format!("code{code}"), Mods::SUPER).is_none());
    }
}

#[test]
fn keyboard_modifiers_alone_do_not_end_capture() {
    for sym in 0xffe1..=0xffee {
        let key = Key {
            code: 29,
            sym,
            mods: KeyMods::CTRL,
            text: None,
        };
        assert_eq!(capture(&key), None);
    }
}

#[test]
fn every_evdev_code_round_trips_with_each_modifier_set() {
    for bits in 0..16 {
        let mut mods = KeyMods::NONE;
        let mut expected = Mods::NONE;
        for (index, (client, wm)) in [
            (KeyMods::SHIFT, Mods::SHIFT),
            (KeyMods::CTRL, Mods::CTRL),
            (KeyMods::ALT, Mods::ALT),
            (KeyMods::LOGO, Mods::SUPER),
        ]
        .into_iter()
        .enumerate()
        {
            if bits & (1 << index) != 0 {
                mods = mods.with(client);
                expected |= wm;
            }
        }

        for code in 1..768 {
            let key = Key {
                code,
                sym: 0,
                text: None,
                mods,
            };
            if (272..=279).contains(&code) {
                assert!(capture(&key).is_none());
                let trigger = super::button(code, mods);
                if code <= 273 && bits == 0 {
                    assert!(trigger.is_none());
                } else {
                    check(&trigger.unwrap(), code, expected);
                }
            } else {
                check(&capture(&key).unwrap(), code, expected);
            }
        }
    }
}

#[test]
fn shifted_and_non_us_text_never_moves_the_binding() {
    for (code, text) in [(2, '!'), (21, 'Z'), (26, 'Ü'), (39, ':'), (13, '+')] {
        let key = Key {
            code,
            sym: text as u32,
            text: Some(text),
            mods: KeyMods::SHIFT,
        };
        check(&capture(&key).unwrap(), code, Mods::SHIFT);
    }
}

#[test]
fn approval_names_the_physical_key_even_for_raw_or_shifted_aliases() {
    for (name, title) in [
        ("exclam", "1"),
        ("SHIFT+exclam", "Shift+1"),
        ("code30", "A"),
        ("code104", "Page Up"),
        ("CTRL+code275", "Ctrl+Mouse 4"),
    ] {
        assert_eq!(Trigger::parse(name).unwrap().description, title);
    }
}

#[test]
fn repeated_modifiers_cannot_hide_the_final_key() {
    for name in ["NUM+num+a", "SHIFT+Shift+BTN_EXTRA"] {
        assert!(Trigger::parse(name).is_none());
    }
}

#[test]
fn mouse_policy_preserves_physical_identity() {
    for (code, name, title) in [(275, "BTN_SIDE", "Mouse 4"), (276, "BTN_EXTRA", "Mouse 5")] {
        assert_eq!(super::button(code, KeyMods::NONE).as_deref(), Some(name));
        let trigger = Trigger::parse(name).unwrap();
        assert_eq!(trigger.description, title);
        check(name, code, Mods::NONE);
        let any = Trigger::parse(&format!("ANY+{name}")).unwrap();
        assert_eq!(any.combo, format!("any+{}", name.to_lowercase()));
        assert!(any.description.contains(title));
    }
    assert_eq!(
        Trigger::parse("CTRL+?SHIFT+BTN_SIDE").unwrap().combo,
        "ctrl+?shift+btn_side"
    );
    for invalid in ["CTRL+?CTRL+a", "ANY+?ALT+a", "?NUM+a", "ANY+ANY+a"] {
        assert!(Trigger::parse(invalid).is_none());
    }
    check("F14", 184, Mods::NONE);
}
