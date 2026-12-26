//! Cover-cropped and aspect-fit premultiplied thumbnails.

use crate::{Error, Image, JPEG_SOI, JpegScale, webp};

mod bars;
mod icon;
mod memory;
mod png;
pub use memory::TileCache;

#[cfg(feature = "svg")]
mod svg;

#[cfg(feature = "thumbnail-cache")]
mod disk;
#[cfg(feature = "thumbnail-cache")]
pub use disk::{DiskCache, Key, ReadTile, TileRead};

/// Packed premultiplied ARGB pixels and their dimensions.
///
/// ```text
/// use stilra_image_thumbnail::thumbnail::Tile;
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
        Self::decode_until(bytes, size, limit, &|| false)
    }

    /// Like [Self::decode], with cancellation points during sequential PNG reduction.
    pub fn decode_until(
        bytes: &[u8],
        size: (usize, usize),
        limit: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, Error> {
        if cancelled() {
            return Err("thumbnail cancelled");
        }
        #[cfg(feature = "svg")]
        if let Some(tile) = svg::decode(bytes, size, limit) {
            return tile;
        }

        Self::decode_raster(bytes, size, limit, false, cancelled)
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
        if let Some(tile) = svg::decode(bytes, size, limit) {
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
    /// use stilra_image_thumbnail::thumbnail::Tile;
    /// let tile = Tile::decode_fit(b"P3 2 1 255 255 0 0 0 0 255", (8, 8), 32)?;
    /// assert_eq!(tile.size, (8, 4));
    /// ```
    pub fn decode_fit(bytes: &[u8], bounds: (usize, usize), limit: usize) -> Result<Self, Error> {
        Self::decode_raster(bytes, bounds, limit, true, &|| false)
    }

    fn decode_raster(
        bytes: &[u8],
        mut size: (usize, usize),
        limit: usize,
        fit: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, Error> {
        let jpeg = bytes
            .starts_with(JPEG_SOI)
            .then(|| crate::JpegFrame::parse(bytes))
            .transpose()?;
        let webp = webp::matches(bytes)
            .then(|| webp::Frame::parse(bytes))
            .transpose()?;

        let (width, height) = if let Some(frame) = &webp {
            frame.display_size()
        } else if let Some(frame) = &jpeg {
            frame.size()
        } else {
            crate::source_size(bytes)?
        };

        let source_pixels = crate::dimensions(width, height)?;

        if source_pixels > limit {
            return Err("thumbnail source exceeds pixel limit");
        }

        crate::dimensions(size.0, size.1)?;

        if fit {
            let orientation = jpeg
                .as_ref()
                .and_then(crate::JpegFrame::exif)
                .and_then(|e| e.orientation);
            let (width, height) = oriented((width, height), orientation);
            let scale = (size.0 as f64 / width as f64).min(size.1 as f64 / height as f64);
            size = (
                ((width as f64 * scale).round() as usize).clamp(1, size.0),
                ((height as f64 * scale).round() as usize).clamp(1, size.1),
            );
        }

        // Avoid paying more for column accumulators than the source plane.
        let shrink = bytes.starts_with(crate::PNG_SIGNATURE)
            && size.0 <= width
            && size.1 <= height
            && size != (width, height)
            && width + size.0 * 8 < source_pixels;
        // opt-switch: owner=image since=2026-12-20
        if shrink && stilra_sys::opt!("image-png-rows") {
            return png::reduce(bytes, (width, height), size, !fit, cancelled);
        }

        let image = if let Some(frame) = jpeg {
            decode_jpeg(frame, size, limit)?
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
    frame: crate::JpegFrame<'_>,
    size: (usize, usize),
    limit: usize,
) -> Result<Image, Error> {
    let metadata = frame.exif();
    let source = frame.size();
    let orientation = metadata.as_ref().and_then(|exif| exif.orientation);

    let (width, height) = oriented(source, orientation);

    if let Some(embedded) = metadata.and_then(|exif| exif.thumbnail)
        && let Some(image) = embedded_preview(embedded, orientation, size, limit)
    {
        let image = bars::cut(image, (width, height));

        if image.width >= size.0 && image.height >= size.1 {
            return Ok(image);
        }
    }

    let ratio = (width / size.0).min(height / size.1);

    let scale = JpegScale::for_ratio(ratio);

    frame.decode(scale, orientation)
}

fn embedded_preview(
    source: &[u8],
    orientation: Option<u8>,
    (width, height): (usize, usize),
    limit: usize,
) -> Option<Image> {
    let frame = crate::JpegFrame::parse(source).ok()?;
    let (source_width, source_height) = oriented(frame.size(), orientation);

    if source_width < width
        || source_height < height
        || crate::dimensions(source_width, source_height).ok()? > limit
    {
        return None;
    }

    frame.decode(JpegScale::Full, orientation).ok()
}

fn crop_size(
    (w, h): (usize, usize),
    (width, height): (usize, usize),
    crop: bool,
) -> (usize, usize) {
    if crop {
        (
            w.min(h * width / height).max(1),
            h.min(w * height / width).max(1),
        )
    } else {
        (w, h)
    }
}

fn sum(sums: &mut [u64; 4], row: &[u32]) {
    for &pixel in row {
        let [alpha, red, green, blue] = pixel.to_be_bytes().map(u64::from);
        sums[0] += alpha * 255;
        sums[1] += alpha * red;
        sums[2] += alpha * green;
        sums[3] += alpha * blue;
    }
}

fn average(sums: [u64; 4], count: usize) -> u32 {
    let weight = (count * 255) as u64;
    u32::from_be_bytes(sums.map(|sum| ((sum + weight / 2) / weight) as u8))
}

fn resize(image: &Image, (width, height): (usize, usize), crop: bool) -> Box<[u32]> {
    let (crop_width, crop_height) = crop_size((image.width, image.height), (width, height), crop);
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
                sum(
                    &mut sums,
                    &image.pixels[row * image.width + first..row * image.width + last],
                );
            }
            pixels.push(average(sums, (last - first) * (end - start)));
        }
    }

    pixels.into_boxed_slice()
}
