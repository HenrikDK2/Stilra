use crate::{Exif, PNG_SIGNATURE, jpeg, jpeg_metadata};

/// Header dimensions and optional borrowed EXIF metadata.
///
/// ```text
/// use stilra_image_decode::ImageMetadata;
/// assert!(ImageMetadata::read(b"not an image").is_none());
/// ```
pub struct ImageMetadata<'a> {
    pub width: u32,
    pub height: u32,
    pub exif: Option<Exif<'a>>,
}

impl<'a> ImageMetadata<'a> {
    /// Reads PNG or JPEG headers without decoding pixels.
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let (width, height) = if let Some(header) = bytes.strip_prefix(PNG_SIGNATURE) {
            if header.get(..8)? != b"\0\0\0\x0dIHDR" {
                return None;
            }

            (
                u32::from_be_bytes(header.get(8..12)?.try_into().ok()?),
                u32::from_be_bytes(header.get(12..16)?.try_into().ok()?),
            )
        } else {
            jpeg::header_dimensions(bytes)?
        };

        (width > 0 && height > 0).then(|| Self {
            width,
            height,
            exif: jpeg_metadata(bytes),
        })
    }
}
