//! Malformed or hostile keymap text: parsing must fail cleanly or stay
//! bounded, never panic, overflow the stack or allocate without limit.

use stilra_keymap::{Keymap, ModifierState, RepeatInfo};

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
fn truncated_and_garbage_input_fails_cleanly() {
    let whole = keymap("10", "[ a, A ]");

    for end in 0..whole.len() {
        let _ = Keymap::parse(&whole[..end]);
    }

    for text in [
        "",
        "}",
        "xkb_keymap",
        "xkb_keymap { xkb_symbols { key <A> { [ ] } } }",
    ] {
        let _ = Keymap::parse(text);
    }

    assert!(Keymap::from_bytes(&[0xff, 0xfe, 0]).is_err());
    assert!(Keymap::from_bytes(b"\0").is_err());

    let mut terminated = whole.into_bytes();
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
