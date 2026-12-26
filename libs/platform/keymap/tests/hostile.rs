//! Malformed or hostile keymap text: parsing must fail cleanly or stay
//! bounded, never panic, overflow the stack or allocate without limit.

use stilra_keymap::{Keymap, Modifier, ModifierState, RepeatInfo};

/// Generous bound on table memory for any keymap with one key.
const SMALL_TABLES: usize = 64 * 1024;

fn keymap(keycode: &str, key_body: &str) -> String {
    format!(
        "xkb_keymap {{ xkb_keycodes {{ <A> = {keycode}; }}; \
         xkb_symbols {{ key <A> {{ {key_body} }}; }}; }};"
    )
}

#[test]
fn huge_keycode_is_ignored() {
    for keycode in ["0xffffffff", "0x10000000", "4096"] {
        let parsed = Keymap::parse(&keymap(keycode, "[ a ]")).expect("parses");
        assert!(parsed.table_bytes() < SMALL_TABLES, "keycode {keycode}");
    }
}

#[test]
fn huge_group_index_is_ignored() {
    let bodies = [
        "symbols[0xffffffff] = [ a ]",
        "type[Group100000000] = \"TWO_LEVEL\"",
        "[ a ], [ b ], [ c ], [ d ], [ e ], [ f ]",
    ];

    for body in bodies {
        let parsed = Keymap::parse(&keymap("10", body)).expect("parses");
        assert!(parsed.table_bytes() < SMALL_TABLES, "body {body}");
    }
}

#[test]
fn deep_nesting_fails_cleanly() {
    let depth = 50_000;

    let text = format!(
        "xkb_keymap {{ xkb_types {{ type \"T\" {{ modifiers = {}Shift{}; }}; }}; }};",
        "(".repeat(depth),
        ")".repeat(depth)
    );

    assert!(Keymap::parse(&text).is_err());
}

#[test]
fn prefixes_before_the_outer_closer_are_rejected() {
    let whole = keymap("10", "[ a, A ]");
    let closer = whole.rfind('}').unwrap();
    for end in 0..=closer {
        assert!(
            Keymap::parse(&whole[..end]).is_err(),
            "prefix ending at {end}"
        );
    }

    assert!(Keymap::parse(&whole[..=closer]).is_ok());
    assert!(Keymap::parse(&whole).is_ok());
    assert!(Keymap::parse(&format!("{whole} unexpected")).is_err());
    assert!(
        Keymap::parse("xkb_keycodes { <A> = 10; }; xkb_symbols { key <A> { [ a ] }; };").is_ok()
    );
}

#[test]
fn unknown_interpret_leaves_specific_and_wildcard_rules_intact() {
    let whole = |rules: &str| {
        format!(
            "xkb_keymap {{ xkb_keycodes {{ <A> = 10; <B> = 11; <C> = 12; }}; \
         xkb_compatibility {{ virtual_modifiers LevelThree; {rules} }}; \
         xkb_symbols {{ key <A> {{ [ a ] }}; key <B> {{ [ b ] }}; key <C> {{ [ c ] }}; \
         modifier_map Mod3 {{ <A> }}; modifier_map Mod4 {{ <B> }}; }}; }};"
        )
    };
    let rules = "interpret a { repeat = True; virtualModifier = LevelThree; }; \
                 interpret Any+Exactly(Mod4) { repeat = False; };";
    let unknown = "interpret NotALegalKeysym { repeat = False; virtualModifier = LevelThree; };";
    for text in [whole(rules), whole(&format!("{unknown} {rules}"))] {
        let parsed = Keymap::parse(&text).unwrap();
        assert!(parsed.repeats(2));
        assert!(!parsed.repeats(3));
        assert!(parsed.repeats(4));
        assert_eq!(parsed.modifier_mask(Modifier::LevelThree), 1 << 5);
    }
}

#[test]
fn truncated_and_garbage_input_fails_cleanly() {
    for text in [
        "",
        "}",
        "xkb_keymap",
        "xkb_keymap { xkb_symbols { key <A> { [ ] } } }",
    ] {
        assert!(Keymap::parse(text).is_err(), "{text:?}");
    }

    assert!(Keymap::from_bytes(&[0xff, 0xfe, 0]).is_err());
    assert!(Keymap::from_bytes(b"\0").is_err());

    let mut terminated = keymap("10", "[ a, A ]").into_bytes();
    terminated.extend([0, 0xff]);
    let parsed = Keymap::from_bytes(&terminated).unwrap();
    assert_eq!(
        parsed.lookup(2, &ModifierState::default()).unwrap().text,
        Some('a')
    );
}

#[test]
fn lookup_outside_keymap_is_none() {
    let parsed = Keymap::parse(&keymap("10", "[ a ]")).expect("parses");
    let state = ModifierState {
        group: u32::MAX,
        ..ModifierState::default()
    };

    assert_eq!(parsed.lookup(u32::MAX, &state), None);
    assert!(parsed.lookup(2, &state).is_some());
    assert!(!parsed.repeats(u32::MAX));
}

#[test]
fn repeat_info_extremes() {
    let fast = RepeatInfo {
        rate: i32::MAX,
        delay: -1,
    };

    assert!(fast.interval().is_some_and(|interval| !interval.is_zero()));
    assert!(fast.delay().is_zero());
    assert_eq!(
        RepeatInfo {
            rate: 0,
            delay: 600
        }
        .interval(),
        None
    );
}

#[test]
fn adversarial_many_types_and_entries_parse_in_linear_time() {
    use std::fmt::Write;
    let mut text = String::from("xkb_keymap { xkb_types { ");
    for i in 0..8_000 {
        let _ = write!(
            text,
            "type \"T{i}\" {{ modifiers = Shift; map[Shift] = Level2; }}; "
        );
    }
    // Single type with many repeated map/preserve entries.
    text.push_str("type \"BIG\" { modifiers = Shift+Lock+Control+Mod1+Mod2+Mod3+Mod4+Mod5; ");
    for i in 0..4_000 {
        let m = if i % 2 == 0 { "Shift" } else { "Control" };
        let _ = write!(text, "map[{m}] = Level2; preserve[{m}] = {m}; ");
    }
    text.push_str("}; }; };");

    let start = std::time::Instant::now();
    let parsed = Keymap::parse(&text).expect("parses");
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "many types/entries took {:?}",
        start.elapsed()
    );
    assert!(parsed.lookup(10, &ModifierState::default()).is_none());
}

#[test]
fn adversarial_many_interprets_and_modifier_map_compile_in_linear_time() {
    use std::fmt::Write;
    let mut text = String::from("xkb_keymap { xkb_keycodes { ");
    for code in 9..1_009 {
        let _ = write!(text, "<K{code}> = {code}; ");
    }
    text.push_str("}; xkb_compatibility { ");
    // Many non-matching interprets for the same keysym and wildcard.
    for _ in 0..8_000 {
        text.push_str("interpret a+Exactly(Mod5) { repeat = False; }; ");
        text.push_str("interpret Any+Exactly(Mod4) { repeat = False; }; ");
    }
    text.push_str("interpret a+AnyOfOrNone(all) { repeat = False; }; ");
    text.push_str("}; xkb_symbols { ");
    for code in 9..1_009 {
        let _ = write!(text, "key <K{code}> {{ [ a, A, a, A ] }}; ");
    }
    for _ in 0..4_000 {
        text.push_str("modifier_map Shift { a }; ");
    }
    text.push_str("}; };");

    let start = std::time::Instant::now();
    let parsed = Keymap::parse(&text).expect("parses");
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "many interprets/modifier_map took {:?}",
        start.elapsed()
    );
    assert!(!parsed.repeats(1));
}
