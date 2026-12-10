//! Damaged configuration text yields diagnostics or a config, never a panic.

use stilra_test::{AllocationProbe, robustness};

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;
use wm_core::config::{Config, DEFAULT_CONFIG};

const MODIFIER: wm_core::keymap::Mods = wm_core::keymap::Mods::SUPER;

#[test]
fn config_parser_survives_damaged_text() {
    let extra = "app \"firefox\" {\n    opacity = 0.9\n}\nbind = Mod+Shift+Q close\n";
    let samples = [DEFAULT_CONFIG, extra].map(str::as_bytes);

    robustness("wm config", &samples, |bytes| {
        let text = String::from_utf8_lossy(bytes);
        let _ = Config::parse(&text, MODIFIER);
    });
}
