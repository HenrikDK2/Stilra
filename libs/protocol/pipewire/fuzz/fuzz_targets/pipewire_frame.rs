#![no_main]

use libfuzzer_sys::fuzz_target;
use stilra_pipewire::frame;

fuzz_target!(|data: &[u8]| {
    // Walk every frame like the connection reader does; a bounded payload keeps allocations small.
    let mut rest = data;
    while let Ok(Some(frame)) = frame::decode(rest, 1 << 16) {
        if frame.consumed == 0 {
            break;
        }
        rest = &rest[frame.consumed..];
    }
});
