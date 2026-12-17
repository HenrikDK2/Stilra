#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // Thumbnail and preview path: every format sniffed by `decode_within`, with a pixel cap.
    let _ = stilra_image::decode_within(data, 1 << 22);
});
