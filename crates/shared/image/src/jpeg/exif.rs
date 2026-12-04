//! EXIF orientation lookup in an APP1 segment.

/// Identifier that starts an EXIF APP1 segment.
const EXIF_HEADER: &[u8] = b"Exif\0\0";

/// Value following the TIFF byte order mark.
const TIFF_MAGIC: u16 = 42;

/// Size of one image file directory entry: tag, type, count, value.
const IFD_ENTRY_SIZE: usize = 12;

/// TIFF tag number of the orientation field.
const ORIENTATION_TAG: u16 = 274;

/// TIFF field type of 16-bit unsigned values.
const SHORT_TYPE: u16 = 3;

/// TIFF data with the byte order given by its header.
struct Tiff<'a> {
    data: &'a [u8],
    little_endian: bool,
}

impl Tiff<'_> {
    fn u16_at(&self, offset: usize) -> Option<u16> {
        let bytes = self.data.get(offset..)?.get(..2)?.try_into().ok()?;
        Some(if self.little_endian {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn u32_at(&self, offset: usize) -> Option<u32> {
        let bytes = self.data.get(offset..)?.get(..4)?.try_into().ok()?;
        Some(if self.little_endian {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }
}

/// Returns the orientation (1 to 8) from the first image file directory, if present and valid.
pub(super) fn orientation(segment: &[u8]) -> Option<u8> {
    let data = segment.strip_prefix(EXIF_HEADER)?;

    let little_endian = match data.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };

    let tiff = Tiff {
        data,
        little_endian,
    };

    if tiff.u16_at(2)? != TIFF_MAGIC {
        return None;
    }

    let directory = usize::try_from(tiff.u32_at(4)?).ok()?;
    let entry_count = usize::from(tiff.u16_at(directory)?);

    for entry_index in 0..entry_count {
        let entry = directory.checked_add(2 + IFD_ENTRY_SIZE * entry_index)?;
        let is_orientation = tiff.u16_at(entry)? == ORIENTATION_TAG
            && tiff.u16_at(entry + 2)? == SHORT_TYPE
            && tiff.u32_at(entry + 4)? == 1;
        if is_orientation {
            return u8::try_from(tiff.u16_at(entry + 8)?)
                .ok()
                .filter(|value| (1..=8).contains(value));
        }
    }

    None
}
