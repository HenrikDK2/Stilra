//! Filename fold table: for every scalar from 128 whose fold differs, a 16-byte record of the
//! scalar (u32 little endian) and its fold (UTF-8, NUL padded to 12). The fold is
//! `NFC(drop marks(NFD(casefold(c))))`, from the Unicode data files.

use super::unicode::Ucd;
use std::path::Path;
use stilra_tool_common::Result;

pub fn generate(dir: &str) -> Result<(Vec<u8>, String)> {
    let ucd = Ucd::load(Path::new(dir))?;
    let mut records = Vec::new();

    for scalar in 128..0x11_0000u32 {
        let Some(character) = char::from_u32(scalar) else {
            continue;
        };

        let folded = ucd.casefold(&[scalar]);
        let kept: Vec<u32> = ucd
            .nfd(&folded)
            .into_iter()
            .filter(|code| !ucd.is_mark(*code))
            .collect();
        let text: String = ucd
            .nfc(&kept)
            .into_iter()
            .map(|code| char::from_u32(code).ok_or(format!("bad scalar {code:x}")))
            .collect::<Result<_>>()?;

        if text != character.to_string() {
            if text.len() > 12 {
                return Err(format!("fold of U+{scalar:04X} exceeds 12 bytes"));
            }

            records.extend(scalar.to_le_bytes());
            let mut padded = [0u8; 12];
            padded[..text.len()].copy_from_slice(text.as_bytes());
            records.extend(padded);
        }
    }

    let summary = format!("Unicode {}: {} records", ucd.version, records.len() / 16);

    Ok((records, summary))
}
