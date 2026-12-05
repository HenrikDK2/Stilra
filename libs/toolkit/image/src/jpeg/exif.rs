//! Borrowed metadata in a JPEG APP1 EXIF segment.

use super::{
    APP1, EOI, SOI, SOS,
    bits::{marker, take, word},
};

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
const ASCII_TYPE: u16 = 2;
const LONG_TYPE: u16 = 4;
const MODEL: u16 = 0x0110;
const EXIF_IFD: u16 = 0x8769;
const DATE_TIME_ORIGINAL: u16 = 0x9003;
const JPEG_OFFSET: u16 = 0x0201;
const JPEG_LENGTH: u16 = 0x0202;

/// Metadata borrowed from a JPEG file. Missing or invalid fields are empty.
///
/// ```no_run
/// let bytes = std::fs::read("photo.jpg").unwrap();
/// if let Some(exif) = stilra_image::jpeg_metadata(&bytes) {
///     println!("Camera: {}", exif.model.unwrap_or("Unknown"));
/// }
/// ```
#[derive(Clone, Copy, Debug, Default)]
pub struct Exif<'a> {
    pub orientation: Option<u8>,
    pub model: Option<&'a str>,
    pub date_time_original: Option<&'a str>,
    pub thumbnail: Option<&'a [u8]>,
}

/// Reads EXIF without decoding the image or allocating. Stops at the first scan.
pub fn jpeg_metadata(mut source: &[u8]) -> Option<Exif<'_>> {
    if marker(&mut source).ok()? != SOI {
        return None;
    }

    while let Ok(tag) = marker(&mut source) {
        if matches!(tag, SOS | EOI) {
            return None;
        }

        let length = word(&mut source).ok()?.checked_sub(2)?;
        let segment = take(&mut source, length).ok()?;

        if tag == APP1
            && let Some(tiff) = Tiff::parse(segment)
        {
            return Some(tiff.metadata());
        }
    }

    None
}

/// TIFF data with the byte order given by its header.
struct Tiff<'a> {
    data: &'a [u8],
    little_endian: bool,
}

impl<'a> Tiff<'a> {
    fn parse(segment: &'a [u8]) -> Option<Self> {
        let data = segment.strip_prefix(EXIF_HEADER)?;
        Self::from_tiff(data)
    }

    fn from_tiff(data: &'a [u8]) -> Option<Self> {
        let little_endian = match data.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };

        let tiff = Self {
            data,
            little_endian,
        };

        (tiff.u16_at(2)? == TIFF_MAGIC).then_some(tiff)
    }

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

    fn offset(&self, position: usize) -> Option<usize> {
        self.u32_at(position).map(|offset| offset as usize)
    }

    fn entries(&self, directory: usize) -> Option<(usize, usize)> {
        let count = usize::from(self.u16_at(directory)?);
        let start = directory + 2;
        let end = start + count * IFD_ENTRY_SIZE;

        self.data.get(start..end)?;

        Some((start, end))
    }

    fn field(&self, directory: usize, tag: u16, kind: u16) -> Option<usize> {
        let (start, end) = self.entries(directory)?;
        (start..end)
            .step_by(IFD_ENTRY_SIZE)
            .find(|&entry| self.u16_at(entry) == Some(tag) && self.u16_at(entry + 2) == Some(kind))
    }

    fn scalar(&self, directory: usize, tag: u16) -> Option<usize> {
        let field = self.field(directory, tag, LONG_TYPE)?;
        (self.u32_at(field + 4)? == 1)
            .then(|| self.offset(field + 8))
            .flatten()
    }

    fn ascii(&self, directory: usize, tag: u16) -> Option<&'a str> {
        let field = self.field(directory, tag, ASCII_TYPE)?;
        let count = self.offset(field + 4)?;

        let start = if count > 4 {
            self.offset(field + 8)?
        } else {
            field + 8
        };
        let bytes = self.data.get(start..)?.get(..count)?;
        let text = std::str::from_utf8(bytes.split(|&byte| byte == 0).next()?)
            .ok()?
            .trim();

        (!text.is_empty()).then_some(text)
    }

    fn orientation(&self, directory: usize) -> Option<u8> {
        let field = self.field(directory, ORIENTATION_TAG, SHORT_TYPE)?;

        if self.u32_at(field + 4)? != 1 {
            return None;
        }

        u8::try_from(self.u16_at(field + 8)?)
            .ok()
            .filter(|value| (1..=8).contains(value))
    }

    fn thumbnail(&self, directory: usize) -> Option<&'a [u8]> {
        let (_, end) = self.entries(directory)?;
        let thumbnail_ifd = self.offset(end).filter(|&offset| offset != 0)?;
        let offset = self.scalar(thumbnail_ifd, JPEG_OFFSET)?;
        let length = self.scalar(thumbnail_ifd, JPEG_LENGTH)?;
        let bytes = self.data.get(offset..)?.get(..length)?;

        bytes.starts_with(crate::JPEG_SOI).then_some(bytes)
    }

    fn metadata(&self) -> Exif<'a> {
        let Some(directory) = self.offset(4) else {
            return Exif::default();
        };

        let original = self
            .scalar(directory, EXIF_IFD)
            .and_then(|exif| self.ascii(exif, DATE_TIME_ORIGINAL));

        Exif {
            orientation: self.orientation(directory),
            model: self.ascii(directory, MODEL),
            date_time_original: original,
            thumbnail: self.thumbnail(directory),
        }
    }
}

/// Returns the orientation (1 to 8) from the first image file directory, if present and valid.
pub(super) fn orientation(segment: &[u8]) -> Option<u8> {
    tiff_orientation(segment.strip_prefix(EXIF_HEADER)?)
}

pub(crate) fn tiff_orientation(bytes: &[u8]) -> Option<u8> {
    let tiff = Tiff::from_tiff(bytes.strip_prefix(EXIF_HEADER).unwrap_or(bytes))?;
    tiff.orientation(tiff.offset(4)?)
}

pub(crate) fn header_dimensions(mut bytes: &[u8]) -> Option<(u32, u32)> {
    use super::bits::byte;
    use super::{SOF0, SOF2};

    if marker(&mut bytes).ok()? != SOI {
        return None;
    }

    loop {
        let tag = marker(&mut bytes).ok()?;

        if matches!(tag, SOS | EOI) {
            return None;
        }

        let size = word(&mut bytes).ok()?.checked_sub(2)?;
        let mut segment = take(&mut bytes, size).ok()?;

        if matches!(tag, SOF0 | SOF2) {
            byte(&mut segment).ok()?;
            let height = word(&mut segment).ok()?;
            let width = word(&mut segment).ok()?;
            return Some((width as u32, height as u32));
        }
    }
}
