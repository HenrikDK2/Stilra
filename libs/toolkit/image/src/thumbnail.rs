//! Cover-cropped and aspect-fit premultiplied thumbnails.

use crate::{Error, Image, JPEG_SOI, JpegScale, jpeg, webp};

mod icon;
mod memory;
pub use memory::TileCache;

#[cfg(feature = "svg")]
mod svg;

#[cfg(feature = "thumbnail-cache")]
mod disk;
#[cfg(feature = "thumbnail-cache")]
pub use disk::{DiskCache, Key};

/// Packed premultiplied ARGB pixels and their dimensions.
///
/// ```text
/// use stilra_image::thumbnail::Tile;
/// let tile = Tile::decode(b"P3 1 1 255 255 0 0", (1, 1), 32)?;
/// assert_eq!(&*tile.pixels, &[0xffff0000]);
/// ```
pub struct Tile {
    pub size: (usize, usize),
    pub pixels: Box<[u32]>,
    source_pixels: usize,
}

impl Tile {
    /// Decode on one worker, checking the source size before allocating pixels.
    pub fn decode(bytes: &[u8], size: (usize, usize), limit: usize) -> Result<Self, Error> {
        #[cfg(feature = "svg")]
        if let Some(tile) = svg::decode(bytes, size) {
            return tile;
        }

        Self::decode_raster(bytes, size, limit, false)
    }

    /// Fit a Windows RT_ICON frame into a fixed tile without clipping its edges.
    pub fn decode_icon_resource(
        bytes: &[u8],
        size: (usize, usize),
        limit: usize,
    ) -> Result<Self, Error> {
        let count = crate::dimensions(size.0, size.1)?;
        let image = crate::ico::decode_resource(bytes, limit)?;
        let source_pixels = image.pixels.len();
        let pixels = icon::fit(image, size, count);
        Ok(Self {
            size,
            pixels,
            source_pixels,
        })
    }

    /// Center an icon in an exact-size transparent tile, without cropping or
    /// distorting non-square images. Preserve the source size for cache limits.
    pub fn decode_icon(bytes: &[u8], size: (usize, usize), limit: usize) -> Result<Self, Error> {
        #[cfg(feature = "svg")]
        if let Some(tile) = svg::decode(bytes, size) {
            return tile;
        }
        let mut tile = Self::decode_fit(bytes, size, limit)?;
        if tile.size != size {
            let mut canvas = vec![0; crate::dimensions(size.0, size.1)?];
            let left = (size.0 - tile.size.0) / 2;
            let top = (size.1 - tile.size.1) / 2;
            for (index, row) in tile.pixels.chunks_exact(tile.size.0).enumerate() {
                let start = (index + top) * size.0 + left;
                canvas[start..start + row.len()].copy_from_slice(row);
            }
            tile.pixels = canvas.into_boxed_slice();
            tile.size = size;
        }
        Ok(tile)
    }

    /// Decode a raster image without cropping, within the given bounds.
    ///
    /// ```text
    /// use stilra_image::thumbnail::Tile;
    /// let tile = Tile::decode_fit(b"P3 2 1 255 255 0 0 0 0 255", (8, 8), 32)?;
    /// assert_eq!(tile.size, (8, 4));
    /// ```
    pub fn decode_fit(bytes: &[u8], bounds: (usize, usize), limit: usize) -> Result<Self, Error> {
        Self::decode_raster(bytes, bounds, limit, true)
    }

    fn decode_raster(
        bytes: &[u8],
        mut size: (usize, usize),
        limit: usize,
        fit: bool,
    ) -> Result<Self, Error> {
        let is_jpeg = bytes.starts_with(JPEG_SOI);
        let webp = webp::matches(bytes)
            .then(|| webp::Frame::parse(bytes))
            .transpose()?;

        let (width, height) = if let Some(frame) = &webp {
            frame.display_size()
        } else {
            crate::source_size(bytes)?
        };

        let source_pixels = crate::dimensions(width, height)?;

        if source_pixels > limit {
            return Err("thumbnail source exceeds pixel limit");
        }

        crate::dimensions(size.0, size.1)?;

        if fit {
            let orientation = is_jpeg
                .then(|| crate::jpeg_metadata(bytes).and_then(|exif| exif.orientation))
                .flatten();
            let (width, height) = oriented((width, height), orientation);
            let scale = (size.0 as f64 / width as f64).min(size.1 as f64 / height as f64);
            size = (
                ((width as f64 * scale).round() as usize).clamp(1, size.0),
                ((height as f64 * scale).round() as usize).clamp(1, size.1),
            );
        }

        let image = if is_jpeg {
            decode_jpeg(bytes, (width, height), size, limit)?
        } else if let Some(frame) = webp {
            frame.decode()?
        } else {
            crate::decode(bytes)?
        };

        Ok(Self {
            size,
            pixels: resize(&image, size, !fit),
            source_pixels,
        })
    }

    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(&*self.pixels)
    }

    pub fn source_pixels(&self) -> usize {
        self.source_pixels
    }
}

fn oriented((width, height): (usize, usize), orientation: Option<u8>) -> (usize, usize) {
    if matches!(orientation, Some(5..=8)) {
        (height, width)
    } else {
        (width, height)
    }
}

fn decode_jpeg(
    bytes: &[u8],
    source: (usize, usize),
    size: (usize, usize),
    limit: usize,
) -> Result<Image, Error> {
    let metadata = crate::jpeg_metadata(bytes);
    let orientation = metadata.as_ref().and_then(|exif| exif.orientation);

    if let Some(embedded) = metadata.and_then(|exif| exif.thumbnail)
        && let Some(image) = embedded_preview(embedded, orientation, size, limit)
    {
        return Ok(image);
    }

    let (width, height) = oriented(source, orientation);
    let ratio = (width / size.0).min(height / size.1);

    let scale = match ratio {
        8.. => JpegScale::Eighth,
        4.. => JpegScale::Quarter,
        2.. => JpegScale::Half,
        _ => JpegScale::Full,
    };

    crate::decode_jpeg(bytes, scale, 1)
}

fn embedded_preview(
    source: &[u8],
    orientation: Option<u8>,
    (width, height): (usize, usize),
    limit: usize,
) -> Option<Image> {
    let (source_width, source_height) = oriented(jpeg::frame_size(source).ok()?, orientation);

    if source_width < width
        || source_height < height
        || crate::dimensions(source_width, source_height).ok()? > limit
    {
        return None;
    }

    jpeg::decode_oriented(source, JpegScale::Full, 1, orientation).ok()
}

fn resize(image: &Image, (width, height): (usize, usize), crop: bool) -> Box<[u32]> {
    let (crop_width, crop_height) = if crop {
        (
            image.width.min(image.height * width / height).max(1),
            image.height.min(image.width * height / width).max(1),
        )
    } else {
        (image.width, image.height)
    };
    let left = (image.width - crop_width) / 2;
    let top = (image.height - crop_height) / 2;
    let mut pixels = Vec::with_capacity(width * height);

    for y in 0..height {
        let start = top + y * crop_height / height;
        let end = (top + (y + 1) * crop_height / height).max(start + 1);

        for x in 0..width {
            let first = left + x * crop_width / width;
            let last = (left + (x + 1) * crop_width / width).max(first + 1);
            let mut sums = [0; 4];

            for row in start..end {
                for &pixel in &image.pixels[row * image.width + first..row * image.width + last] {
                    let [alpha, red, green, blue] = pixel.to_be_bytes().map(u64::from);
                    sums[0] += alpha * 255;
                    sums[1] += alpha * red;
                    sums[2] += alpha * green;
                    sums[3] += alpha * blue;
                }
            }

            let weight = ((last - first) * (end - start) * 255) as u64;
            pixels.push(u32::from_be_bytes(
                sums.map(|sum| ((sum + weight / 2) / weight) as u8),
            ));
        }
    }

    pixels.into_boxed_slice()
}
