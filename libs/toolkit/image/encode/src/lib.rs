//! Lossless PNG encoding and extraction of embedded PNG documents.
#![forbid(unsafe_code)]

mod crc;
mod encode;
pub use encode::{Level, Png};
use stilra_image_api::{Error, Image, PNG_SIGNATURE, dimensions, spawn_worker};

impl crate::Png {
    /// Isolate one embedded PNG from surrounding data, checking each chunk's
    /// length and CRC through IEND. The decoder still validates the image.
    pub fn checked_prefix(bytes: &[u8]) -> Option<&[u8]> {
        let mut chunks = bytes.strip_prefix(PNG_SIGNATURE)?;
        if !chunks.starts_with(b"\0\0\0\rIHDR") {
            return None;
        }
        let mut image_data = false;
        loop {
            let size = u32::from_be_bytes(chunks.get(..4)?.try_into().ok()?) as usize;
            let (chunk, rest) = chunks.split_at_checked(size.checked_add(12)?)?;
            let payload = &chunk[4..size + 8];
            if crate::crc::crc32(payload).to_be_bytes() != chunk[size + 8..] {
                return None;
            }
            match &payload[..4] {
                b"IEND" => {
                    return (size == 0 && image_data).then_some(&bytes[..bytes.len() - rest.len()]);
                }
                b"IDAT" => image_data = true,
                _ => {}
            }
            chunks = rest;
        }
    }
}
