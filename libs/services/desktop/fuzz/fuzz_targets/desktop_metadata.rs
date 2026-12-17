#![no_main]

use libfuzzer_sys::fuzz_target;
use stilra_desktop::{DesktopEntry, Locale, MimeGlobs, ini};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let _ = ini::parse(text);
    let _ = DesktopEntry::parse("fuzz.desktop", text, &Locale::parse("de_DE@euro"));
    let _ = MimeGlobs::parse(text);
});
