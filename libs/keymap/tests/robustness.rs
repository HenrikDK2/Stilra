//! Damaged keymap text fails cleanly: no panic, hang or huge allocation.

use stilra_keymap::{Keymap, US_DE_XKB, US_XKB};
use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

const DE_FIXTURE: &str = include_str!("fixtures/de.xkb");

#[test]
fn parser_survives_damaged_keymaps() {
    let samples = [US_XKB, US_DE_XKB, DE_FIXTURE].map(str::as_bytes);

    robustness("keymap", &samples, |bytes| {
        let _ = Keymap::from_bytes(bytes);
    });
}
