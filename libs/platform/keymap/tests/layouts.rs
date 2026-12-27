//! Keymaps as compositors send them, checked against libxkbcommon.
//!
//! Each fixture is the text libxkbcommon serializes for
//! wl_keyboard.keymap; `<layout>.expected` holds the keysym and character
//! xkb_state reported for every key in a set of modifier states, plus keys
//! that do not repeat. Both were generated once with libxkbcommon 1.13.2 and xkeyboard-config
//! (`xkbcli compile-keymap` for the text); the files are the reference, no generator is kept.

use std::collections::{HashMap, HashSet};
use stilra_keymap::{Keymap, ModifierState};

const SHIFT: u32 = 0x01;
const LOCK: u32 = 0x02;
const CONTROL: u32 = 0x04;
const NUM_LOCK: u32 = 0x10;
const LEVEL_THREE: u32 = 0x80;
const LEGACY_MAX_EVDEV: u32 = 255;
// Pinned libxkbcommon 1.13.2 reports these keysyms in all STATES, with repeat and
// no Unicode text. Unbound entries provide boundary checks for the same keymaps.
const HIGH_KEYS: [(u32, Option<u32>); 9] = [
    (256, None),
    (352, Some(0x1008_1160)),
    (372, Some(0x1008_ffb8)),
    (431, Some(0x1008_11af)),
    (464, Some(0x1008_11d0)),
    (528, Some(0x1008_1210)),
    (592, Some(0x1008_1250)),
    (704, None),
    (767, None),
];

/// Modifier states of the `.expected` files.
const STATES: [(&str, ModifierState); 14] = [
    ("base", state(0, 0, 0, 0)),
    ("shift", state(SHIFT, 0, 0, 0)),
    ("latched-shift", state(0, SHIFT, 0, 0)),
    ("caps", state(0, 0, LOCK, 0)),
    ("shift-caps", state(SHIFT, 0, LOCK, 0)),
    ("level3", state(LEVEL_THREE, 0, 0, 0)),
    ("shift-level3", state(SHIFT | LEVEL_THREE, 0, 0, 0)),
    ("caps-level3", state(LEVEL_THREE, 0, LOCK, 0)),
    ("num", state(0, 0, NUM_LOCK, 0)),
    ("shift-num", state(SHIFT, 0, NUM_LOCK, 0)),
    ("control", state(CONTROL, 0, 0, 0)),
    ("group2", state(0, 0, 0, 1)),
    ("shift-group2", state(SHIFT, 0, 0, 1)),
    ("level3-group2", state(LEVEL_THREE, 0, 0, 1)),
];

const fn state(depressed: u32, latched: u32, locked: u32, group: u32) -> ModifierState {
    ModifierState {
        depressed,
        latched,
        locked,
        group,
    }
}

struct Expected {
    /// (evdev, state name) -> (keysym, code point or 0).
    lookups: HashMap<(u32, String), (u32, u32)>,
    no_repeat: HashSet<u32>,
}

fn read_expected(layout: &str) -> Expected {
    let path = format!("{}/tests/fixtures/{layout}.expected", manifest_dir());
    let text = std::fs::read_to_string(path).expect("expected file");

    let mut expected = Expected {
        lookups: HashMap::new(),
        no_repeat: HashSet::new(),
    };

    for line in text.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        let evdev = fields[0].parse().expect("evdev code");

        if fields[1] == "no-repeat" {
            expected.no_repeat.insert(evdev);
            continue;
        }

        let hex = |field: &str| u32::from_str_radix(field, 16).expect("hex value");
        let entry = (hex(fields[2]), hex(fields[3]));
        expected
            .lookups
            .insert((evdev, fields[1].to_owned()), entry);
    }

    expected
}

fn fixture(layout: &str) -> Vec<u8> {
    let location = if layout == "us-de" {
        "src"
    } else {
        "tests/fixtures"
    };
    let path = format!("{}/{location}/{layout}.xkb", manifest_dir());
    let mut bytes = std::fs::read(path).expect("fixture");

    // wl_keyboard.keymap mappings end with a NUL byte.
    bytes.push(0);

    bytes
}

/// Compares every key in every state; returns readable mismatches.
fn mismatches(keymap: &Keymap, expected: &Expected) -> Vec<String> {
    let mut found = Vec::new();

    let low = (1..=LEGACY_MAX_EVDEV).map(|key| (key, None));
    let high = HIGH_KEYS.into_iter().map(|(key, sym)| (key, Some(sym)));
    for (evdev, high) in low.chain(high) {
        let repeats =
            high.map_or_else(|| !expected.no_repeat.contains(&evdev), |sym| sym.is_some());
        if keymap.repeats(evdev) != repeats {
            found.push(format!("key {evdev}: repeats {}", keymap.repeats(evdev)));
        }

        for (name, modifiers) in &STATES {
            let want = match high {
                Some(sym) => sym.map(|sym| (sym, 0)),
                None => expected.lookups.get(&(evdev, (*name).to_owned())).copied(),
            };

            let got = keymap
                .lookup(evdev, modifiers)
                .map(|lookup| (lookup.keysym, lookup.text.map_or(0, u32::from)));

            if got != want {
                found.push(format!("key {evdev} {name}: got {got:x?}, want {want:x?}"));
            }
        }
    }

    found
}

#[test]
fn comparison_reports_a_high_key_mismatch() {
    let map = Keymap::parse(
        "xkb_keymap { xkb_keycodes { <I360> = 360; }; xkb_symbols { key <I360> { [ a ] }; }; };",
    )
    .unwrap();
    let found = mismatches(&map, &read_expected("us"));
    for (state, _) in STATES {
        assert!(
            found
                .iter()
                .any(|line| line.starts_with(&format!("key 352 {state}:")))
        );
    }
}

fn check_layout(layout: &str, keymap_text: &[u8]) {
    let keymap = Keymap::from_bytes(keymap_text).expect("keymap parses");
    let found = mismatches(&keymap, &read_expected(layout));
    let shown: Vec<&String> = found.iter().take(20).collect();
    assert!(
        found.is_empty(),
        "{layout}: {} mismatches: {shown:#?}",
        found.len()
    );
}

#[test]
fn layouts_match_libxkbcommon() {
    let layouts = [
        "us",
        "us-intl",
        "de",
        "no",
        "dk",
        "us-de",
        "de-caps-level3",
        "de-neo",
        "az",
        "gr",
    ];

    for layout in layouts {
        check_layout(layout, &fixture(layout));
    }
}

#[test]
fn wm_keymap_matches_libxkbcommon() {
    // The named-keysym keymap our compositor sends today.
    let wm_keymap = stilra_keymap::US_XKB.as_bytes();
    check_layout("us", wm_keymap);
}

/// The installed `xkbcli` (the one the compositor runs) still writes keymaps the parser reads
/// as the pinned libxkbcommon did (`nix/upstream-pins.toml`). Without `xkbcli` on PATH the
/// case prints `skipped:` and passes; the upstream drift workflow fails on that line.
#[test]
fn installed_xkbcli_keymaps_match_the_fixtures() {
    if std::process::Command::new("xkbcli")
        .arg("--help")
        .output()
        .is_err()
    {
        return eprintln!("skipped: xkbcli not on PATH");
    }

    for layout in ["us", "de", "dk", "no"] {
        let mut text = stilra_keymap::compile_layouts(&[layout.into()])
            .unwrap_or_else(|error| panic!("{layout}: {error}"))
            .into_bytes();
        text.push(0);
        check_layout(layout, &text);
    }
}

/// Cargo exports the live manifest directory when it runs the test. The compile-time value
/// breaks when the test binary was built outside the sandbox's `/workspace` mount.
fn manifest_dir() -> String {
    std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").into())
}
