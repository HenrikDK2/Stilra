#![no_main]

use libfuzzer_sys::fuzz_target;
use stilra_config::{Look, theme};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = theme::parse(text, "panel");
    let _ = Look::parse(text);
});
