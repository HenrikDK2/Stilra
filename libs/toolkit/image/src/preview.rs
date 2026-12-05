use crate::{Error, Image, JPEG_SOI, JpegScale, Mode, PNG_SIGNATURE, decode, decode_jpeg, jpeg};

/// Small fitted raster and the source dimensions of a PNG or JPEG.
///
/// ```no_run
/// let bytes = std::fs::read("photo.jpg")?;
/// if let Ok(preview) = stilra_image::Preview::decode(&bytes, 96) {
///     println!("{:?}", preview.source_size);
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct Preview {
    pub source_size: (usize, usize),
    pub image: Image,
}

impl Preview {
    /// Decode on the calling thread. Sources above 16 megapixels are rejected.
    pub fn decode(bytes: &[u8], edge: usize) -> Result<Self, Error> {
        let jpeg = bytes.starts_with(JPEG_SOI);

        let source_size = if jpeg {
            jpeg::frame_size(bytes)?
        } else {
            png_size(bytes)?
        };
        let (width, height) = source_size;

        if crate::dimensions(width, height)? > 16 * 1024 * 1024 || !(1..=512).contains(&edge) {
            return Err("unsupported preview dimensions");
        }

        let decoded = if jpeg {
            let ratio = width.max(height) / edge;

            let scale = match ratio {
                8.. => JpegScale::Eighth,
                4.. => JpegScale::Quarter,
                2.. => JpegScale::Half,
                _ => JpegScale::Full,
            };

            decode_jpeg(bytes, scale, 1)?
        } else {
            decode(bytes)?
        };
        let longest = decoded.width.max(decoded.height);
        let width = (edge * decoded.width / longest).max(1);
        let height = (edge * decoded.height / longest).max(1);
        let pixels =
            crate::render_with_workers(Some(&decoded), width, height, Mode::Stretch, 0x303030, 1)?;

        Ok(Self {
            source_size,
            image: Image {
                width,
                height,
                pixels,
            },
        })
    }
}

pub(crate) fn png_size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    let header = bytes
        .strip_prefix(PNG_SIGNATURE)
        .ok_or("unsupported preview image")?;
    let header = header.get(..16).ok_or("truncated PNG header")?;

    if &header[4..8] != b"IHDR" {
        return Err("missing PNG header");
    }

    let size = |offset| {
        u32::from_be_bytes(header[offset..offset + 4].try_into().expect("four bytes")) as usize
    };

    Ok((size(8), size(12)))
}
