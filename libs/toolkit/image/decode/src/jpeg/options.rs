//! Public JPEG preview options.

use crate::{Error, Image};

/// JPEG sample density. Reduced modes produce dimensions rounded up to the
/// nearest output sample.
///
/// ```text
/// assert_eq!(stilra_image_decode::JpegScale::default(), stilra_image_decode::JpegScale::Full);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JpegScale {
    #[default]
    Full,
    Half,
    Quarter,
    Eighth,
}

impl JpegScale {
    /// The smallest scale that keeps at least one output sample per `ratio` source pixels.
    pub fn for_ratio(ratio: usize) -> JpegScale {
        match ratio {
            8.. => Self::Eighth,
            4.. => Self::Quarter,
            2.. => Self::Half,
            _ => Self::Full,
        }
    }

    /// Source pixels per output pixel along each axis.
    pub(super) fn divisor(self) -> usize {
        match self {
            Self::Full => 1,
            Self::Half => 2,
            Self::Quarter => 4,
            Self::Eighth => 8,
        }
    }
}

/// Decodes JPEG with the given sample density. `workers` is accepted for
/// compatibility; decoding runs on the calling thread.
///
/// ```text
/// use stilra_image_decode::{JpegScale, decode_jpeg};
/// let bytes = include_bytes!("../../../tests/images/2x2-progressive.jpg");
/// let preview = decode_jpeg(bytes, JpegScale::Eighth, 1)?;
/// assert_eq!((preview.width, preview.height), (1, 1));
/// ```
pub fn decode_jpeg(source: &[u8], scale: JpegScale, workers: usize) -> Result<Image, Error> {
    super::decode_oriented(source, scale, workers, None)
}
