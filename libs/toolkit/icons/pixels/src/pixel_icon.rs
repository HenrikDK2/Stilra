use crate::load::{Raster, scale_image};
use std::{cell::RefCell, rc::Rc};
use stilra_image_decode::Image;

/// Source pixels with a bounded cache of output-sized rasters.
///
/// ```text
/// let icon = stilra_icons_pixels::PixelIcon::argb(1, 1, vec![0xffff0000]).unwrap();
/// icon.with_raster(24, |pixels| assert_eq!(pixels.len(), 24 * 24));
/// ```
#[derive(Clone, Debug)]
pub struct PixelIcon(Rc<Source>);

#[derive(Debug)]
struct Source {
    image: Image,
    rasters: RefCell<Vec<Raster>>,
    raster_bytes: usize,
}

impl PartialEq for PixelIcon {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
            || (self.size() == other.size() && self.0.image.pixels == other.0.image.pixels)
    }
}

impl PixelIcon {
    /// Read a packed square of native-endian, premultiplied ARGB pixels.
    pub fn read_argb(side: u32, file: std::fs::File) -> Option<Self> {
        use std::os::unix::fs::FileExt;

        if !(1..=512).contains(&side) {
            return None;
        }

        let mut bytes = vec![0; (side * side * 4) as usize];
        file.read_exact_at(&mut bytes, 0).ok()?;
        let pixels = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| {
                let pixel = u32::from_ne_bytes(*bytes);
                straight_argb(pixel)
            })
            .collect();

        Self::argb(side as usize, side as usize, pixels)
    }

    pub fn argb(width: usize, height: usize, pixels: Vec<u32>) -> Option<Self> {
        (width > 0 && height > 0 && width <= 512 && height <= 512 && pixels.len() == width * height)
            .then(|| {
                Self(Rc::new(Source {
                    image: Image {
                        width,
                        height,
                        pixels,
                    },
                    rasters: RefCell::default(),
                    raster_bytes: usize::MAX,
                }))
            })
    }

    pub fn png(bytes: &[u8]) -> Option<Self> {
        Self::from_image(Self::decode_png(bytes)?)
    }

    /// Like `png`, but limit retained scaled rasters. Larger sizes still paint.
    pub fn png_with_raster_limit(bytes: &[u8], limit: usize) -> Option<Self> {
        let mut icon = Self::png(bytes)?;
        Rc::get_mut(&mut icon.0)?.raster_bytes = limit;
        Some(icon)
    }

    /// Decodes a bounded PNG on a worker before constructing the local icon cache.
    /// ```ignore
    /// let image = PixelIcon::decode_png(bytes);
    /// ```
    pub fn decode_png(bytes: &[u8]) -> Option<Image> {
        let [w0, w1, w2, w3, h0, h1, h2, h3] = bytes.get(16..24)? else {
            return None;
        };

        let width = u32::from_be_bytes([*w0, *w1, *w2, *w3]);
        let height = u32::from_be_bytes([*h0, *h1, *h2, *h3]);

        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || width > 512 || height > 512 {
            return None;
        }

        stilra_image_decode::decode(bytes).ok()
    }

    /// Wraps decoded pixels for the renderer's local icon cache.
    /// ```ignore
    /// let icon = PixelIcon::from_image(image);
    /// ```
    pub fn from_image(image: Image) -> Option<Self> {
        Self::argb(image.width, image.height, image.pixels)
    }

    pub fn size(&self) -> (usize, usize) {
        (self.0.image.width, self.0.image.height)
    }

    pub fn with_raster(&self, side: u32, paint: impl FnOnce(&[u32])) {
        let side = side.clamp(1, 512);
        let mut rasters = self.0.rasters.borrow_mut();

        let index = if let Some(index) = rasters.iter().position(|raster| raster.side == side) {
            index
        } else {
            let scaled = scale_image(&self.0.image, side);
            let Some(room) = self.0.raster_bytes.checked_sub(scaled.bytes()) else {
                paint(&scaled.pixels);
                return;
            };
            while rasters.len() == 4 || rasters.iter().map(Raster::bytes).sum::<usize>() > room {
                rasters.remove(0);
            }

            rasters.push(scaled);
            rasters.len() - 1
        };
        paint(&rasters[index].pixels);
    }
}

pub fn straight_argb(pixel: u32) -> u32 {
    let alpha = pixel >> 24;

    if alpha == 0 || alpha == 255 {
        return pixel;
    }

    let channel = |shift: u32| (((pixel >> shift) & 255) * 255 / alpha).min(255);

    alpha << 24 | channel(16) << 16 | channel(8) << 8 | channel(0)
}

#[test]
fn scaled_artwork_budget_keeps_only_small_rasters() {
    let image = Image {
        width: 1,
        height: 1,
        pixels: vec![0xff00ff00],
    };
    let bytes = stilra_image_encode::Png::encode(&image).unwrap();
    let icon = PixelIcon::png_with_raster_limit(&bytes, 16 * 1024).unwrap();
    for side in [24, 32, 63, 64, 96] {
        icon.with_raster(side, |pixels| {
            assert_eq!(pixels.len(), (side * side) as usize)
        });
        let cached: usize = icon.0.rasters.borrow().iter().map(Raster::bytes).sum();
        assert!(cached <= 16 * 1024);
    }
}
