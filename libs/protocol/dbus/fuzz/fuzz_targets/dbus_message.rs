#![no_main]

use libfuzzer_sys::fuzz_target;
use stilra_dbus::Message;

fuzz_target!(|data: &[u8]| {
    let _ = Message::decode(data);
    let _ = Message::decode_packed(data);
});
