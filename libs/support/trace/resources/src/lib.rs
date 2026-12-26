//! Resource sampler and streaming JSON output shared with profiler exports.
#![forbid(unsafe_code)]
use std::io::{self, Write};

pub mod modules;
pub mod resources;

/// Write a JSON string without allocating an escaped copy.
pub fn json_string(output: &mut impl Write, value: &str) -> io::Result<()> {
    output.write_all(b"\"")?;

    for character in value.chars() {
        match character {
            '"' => output.write_all(b"\\\"")?,
            '\\' => output.write_all(b"\\\\")?,
            '\0'..='\u{1f}' => write!(output, "\\u{:04x}", u32::from(character))?,
            _ => output.write_all(character.encode_utf8(&mut [0; 4]).as_bytes())?,
        }
    }

    output.write_all(b"\"")
}
