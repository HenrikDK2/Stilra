#![no_main]

use libfuzzer_sys::fuzz_target;
use wm_core::config::Config;
use wm_core::keymap::Mods;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = Config::parse(text, Mods::SUPER);
    let _ = Config::parse(text, Mods::ALT);
});
