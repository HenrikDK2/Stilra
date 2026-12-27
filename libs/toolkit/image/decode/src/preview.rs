use crate::{Error, Image, JPEG_SOI, JpegFrame, JpegScale, Mode, PNG_SIGNATURE, decode};

/// Small fitted raster and the source dimensions of a PNG or JPEG.
///
/// ```no_run
/// let bytes = std::fs::read("photo.jpg")?;
/// if let Ok(preview) = stilra_image_decode::Preview::decode(&bytes, 96) {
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
        Self::fit(bytes, edge, false)
    }

    /// Resize a notification icon using the same straight-alpha samples as raw image hints.
    pub fn icon(bytes: &[u8], edge: usize) -> Result<Self, Error> {
        Self::fit(bytes, edge, true)
    }

    fn fit(bytes: &[u8], edge: usize, icon: bool) -> Result<Self, Error> {
        let jpeg = bytes
            .starts_with(JPEG_SOI)
            .then(|| JpegFrame::parse(bytes))
            .transpose()?;

        let source_size = if let Some(frame) = &jpeg {
            frame.size()
        } else {
            png_size(bytes)?
        };
        let (width, height) = source_size;

        if crate::dimensions(width, height)? > 16 * 1024 * 1024 || !(1..=512).contains(&edge) {
            return Err("unsupported preview dimensions");
        }

        let decoded = if let Some(frame) = &jpeg {
            let ratio = width.max(height) / edge;

            let scale = JpegScale::for_ratio(ratio);

            frame.decode(scale, None)?
        } else {
            decode(bytes)?
        };
        let longest = decoded.width.max(decoded.height);
        let width = (edge * decoded.width / longest).max(1);
        let height = (edge * decoded.height / longest).max(1);
        let pixels = if icon && jpeg.is_none() {
            let mut pixels = Vec::with_capacity(width * height);
            for y in 0..height {
                let row = y * decoded.height / height * decoded.width;
                pixels.extend((0..width).map(|x| decoded.pixels[row + x * decoded.width / width]));
            }
            pixels
        } else {
            crate::render_with_workers(Some(&decoded), width, height, Mode::Stretch, 0x303030, 1)?
        };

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
