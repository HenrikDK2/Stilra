//! PNG chunk stream: framing, CRC checks and chunk ordering rules.

use super::Header;
use crate::Error;

/// Bit 5 of a chunk type's first byte marks an ancillary (skippable) chunk.
const ANCILLARY_BIT: u8 = 0x20;
/// A palette holds at most 256 RGB entries.
const MAX_PALETTE_LEN: usize = 256 * 3;
const CRC_POLYNOMIAL: u32 = 0xedb8_8320;
const CRC_TABLE: [u32; 256] = crc_table();

const fn crc_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;

    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;

        while bit < 8 {
            value = (value >> 1) ^ (CRC_POLYNOMIAL & 0u32.wrapping_sub(value & 1));
            bit += 1;
        }

        table[index] = value;
        index += 1;
    }

    table
}

/// CRC-32 of `bytes` as stored in a PNG chunk.
fn crc32(bytes: &[u8]) -> u32 {
    let register = bytes.iter().fold(!0u32, |register, byte| {
        (register >> 8) ^ CRC_TABLE[((register as u8) ^ byte) as usize]
    });
    !register
}

/// Reads a big-endian 32-bit integer from exactly four bytes.
pub(super) fn be_u32(bytes: &[u8]) -> Result<u32, Error> {
    let array = bytes.try_into().map_err(|_| "invalid PNG integer")?;
    Ok(u32::from_be_bytes(array))
}

/// One CRC-checked chunk: four type bytes and its payload.
struct Chunk<'a> {
    kind: &'a [u8],
    data: &'a [u8],
}

/// Splits the next chunk off `stream` and verifies its CRC.
fn next_chunk<'a>(stream: &mut &'a [u8]) -> Result<Chunk<'a>, Error> {
    let length = be_u32(stream.get(..4).ok_or("short chunk")?)? as usize;

    // The CRC covers the four type bytes and the data.
    let typed_data = stream
        .get(4..)
        .and_then(|rest| rest.get(..length.checked_add(4)?))
        .ok_or("truncated chunk")?;
    *stream = &stream[4 + typed_data.len()..];

    let stored_crc = be_u32(stream.get(..4).ok_or("missing CRC")?)?;

    if stored_crc != crc32(typed_data) {
        return Err("bad PNG CRC");
    }

    *stream = &stream[4..];

    let (kind, data) = typed_data.split_at(4);

    Ok(Chunk { kind, data })
}

/// Position in the stream relative to the image data chunks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageData {
    NotYet,
    /// Inside the run of consecutive IDAT chunks.
    Reading,
    /// A non-IDAT chunk followed the IDAT run; more IDAT is an error.
    Finished,
}

/// Chunks the decoder needs, borrowed from the input.
pub(super) struct Chunks<'a> {
    pub(super) header: Header,
    /// PLTE payload: RGB triples, possibly empty.
    pub(super) palette: &'a [u8],
    /// tRNS payload: palette alphas or a color key, possibly empty.
    pub(super) transparency: &'a [u8],
    /// Concatenated IDAT payloads.
    pub(super) compressed: Vec<u8>,
}

fn is_valid_palette(data: &[u8]) -> bool {
    !data.is_empty() && data.len() <= MAX_PALETTE_LEN && data.len().is_multiple_of(3)
}

/// Reads every chunk up to and including IEND, enforcing chunk order.
pub(super) fn read(mut stream: &[u8]) -> Result<Chunks<'_>, Error> {
    let mut header = None;
    let mut palette = &[][..];
    let mut transparency = &[][..];
    let mut compressed = Vec::new();
    let mut image_data = ImageData::NotYet;

    while !stream.is_empty() {
        let chunk = next_chunk(&mut stream)?;

        if header.is_none() && chunk.kind != b"IHDR" {
            return Err("missing IHDR");
        }

        if image_data == ImageData::Reading && chunk.kind != b"IDAT" {
            image_data = ImageData::Finished;
        }

        let before_image_data = image_data == ImageData::NotYet;

        match chunk.kind {
            b"IHDR" if header.is_none() => header = Some(Header::parse(chunk.data)?),
            b"PLTE" if before_image_data && palette.is_empty() && is_valid_palette(chunk.data) => {
                palette = chunk.data;
            }
            b"tRNS" if before_image_data && transparency.is_empty() && !chunk.data.is_empty() => {
                transparency = chunk.data;
            }
            b"IDAT" if image_data != ImageData::Finished => {
                image_data = ImageData::Reading;
                compressed.extend_from_slice(chunk.data);
            }
            b"IEND" if !before_image_data && chunk.data.is_empty() && stream.is_empty() => {
                return Ok(Chunks {
                    header: header.ok_or("missing IHDR")?,
                    palette,
                    transparency,
                    compressed,
                });
            }
            kind if kind[0] & ANCILLARY_BIT != 0 && kind != b"tRNS" => (),
            _ => return Err("unexpected PNG chunk"),
        }
    }

    Err("missing IEND")
}
