//! Parse and lookup cost of a keymap and retained table bytes.
//!
//! cargo run --release -p shared-keymap --example keymap-cost [keymap.xkb]
//! Defaults to the German test fixture.

use shared_keymap::{Keymap, ModifierState};
use std::hint::black_box;
use std::time::Instant;

const PARSE_ROUNDS: u32 = 200;
const LOOKUP_ROUNDS: u32 = 20_000;
const KEY_COUNT: u32 = 255;

fn main() {
    let default_path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/de.xkb");
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| default_path.to_owned());
    let bytes = std::fs::read(&path).expect("read keymap");

    // The first parse also builds the process-wide keysym name tables.
    let start = Instant::now();
    let keymap = Keymap::from_bytes(&bytes).expect("parse keymap");
    let first_parse = start.elapsed();

    let start = Instant::now();

    for _ in 0..PARSE_ROUNDS {
        black_box(Keymap::from_bytes(black_box(&bytes)).expect("parse keymap"));
    }

    let parse = start.elapsed() / PARSE_ROUNDS;

    let states = [
        ModifierState::default(),
        ModifierState {
            depressed: 1,
            ..ModifierState::default()
        },
        ModifierState {
            locked: 2,
            depressed: 0x80,
            ..ModifierState::default()
        },
    ];

    let start = Instant::now();
    let mut found = 0u32;

    for round in 0..LOOKUP_ROUNDS {
        let state = &states[round as usize % states.len()];

        for key in 1..=KEY_COUNT {
            found += u32::from(black_box(&keymap).lookup(black_box(key), state).is_some());
        }
    }

    let lookups = LOOKUP_ROUNDS * KEY_COUNT;
    let lookup_ns = start.elapsed().as_nanos() as f64 / f64::from(lookups);

    println!("keymap {path}: {} bytes", bytes.len());
    println!("first parse {first_parse:?} (includes keysym tables)");
    println!("parse {parse:?}");
    println!("lookup {lookup_ns:.1} ns ({found} hits of {lookups})");
    println!("retained tables {} bytes", keymap.table_bytes());
}
