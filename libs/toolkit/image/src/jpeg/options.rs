//! Public JPEG preview options.

use crate::{Error, Image};

/// JPEG sample density. Reduced modes transform fewer DCT coefficients and
/// produce dimensions rounded up to the nearest output sample.
///
/// ```
/// assert_eq!(stilra_image::JpegScale::default(), stilra_image::JpegScale::Full);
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
    pub(super) fn side(self) -> usize {
        match self {
            Self::Full => 8,
            Self::Half => 4,
            Self::Quarter => 2,
            Self::Eighth => 1,
        }
    }

    pub(super) fn block(
        self,
        block: &[i32; 64],
        quant: &[u16; 64],
        matrix: &[[f64; 8]; 8],
        output: &mut [u8],
    ) {
        match self {
            Self::Full => output.copy_from_slice(&super::pixels::idct(block, quant, matrix)),
            Self::Half => super::reduced::idct::<4>(block, quant, matrix, output),
            Self::Quarter => super::reduced::idct::<2>(block, quant, matrix, output),
            Self::Eighth => super::reduced::idct::<1>(block, quant, matrix, output),
        }
    }
}

/// Decodes JPEG with the given DCT sample density and maximum total workers.
/// A cap of one (or zero) keeps all work on the calling thread.
///
/// ```
/// use stilra_image::{JpegScale, decode_jpeg};
/// let bytes = include_bytes!("../../tests/images/2x2-progressive.jpg");
/// let preview = decode_jpeg(bytes, JpegScale::Eighth, 1)?;
/// assert_eq!((preview.width, preview.height), (5, 3));
/// # Ok::<(), stilra_image::Error>(())
/// ```
pub fn decode_jpeg(source: &[u8], scale: JpegScale, workers: usize) -> Result<Image, Error> {
    super::decode_with(source, scale, workers)
}
