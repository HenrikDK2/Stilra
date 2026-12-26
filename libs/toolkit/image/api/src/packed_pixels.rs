//! Lossless storage for opaque ARGB rasters.

/// Opaque ARGB pixels stored at three bytes per pixel in complete groups.
///
/// ```
/// use stilra_image_api::PackedPixels;
/// let pixels = [
///     0xff00_0000, 0xffff_ffff, 0xffff_0000, 0xff00_ff00,
///     0xff00_00ff, 0xff01_2345, 0xfffe_9876, 0xff80_4030,
/// ];
/// for count in 0..=pixels.len() {
///     let packed = PackedPixels::from_opaque(pixels[..count].to_vec());
///     assert_eq!(packed.retained_bytes(), 4 * (count - count / 4));
///     assert_eq!(packed.iter().collect::<Vec<_>>(), pixels[..count]);
///     assert_eq!(packed.into_pixels(), pixels[..count]);
/// }
/// ```
pub struct PackedPixels {
    words: Vec<u32>,
    pixels: usize,
}

impl PackedPixels {
    /// Pack opaque 0xAARRGGBB pixels in place. Every input alpha must be 255.
    /// A partial group stays in its original format.
    pub fn from_opaque(mut pixels: Vec<u32>) -> Self {
        debug_assert!(pixels.iter().all(|pixel| pixel >> 24 == 255));

        let count = pixels.len();
        let groups = count / 4;

        for group in 0..groups {
            let source = group * 4;
            let target = group * 3;
            let a = pixels[source];
            let b = pixels[source + 1];
            let c = pixels[source + 2];
            let d = pixels[source + 3];
            pixels[target] = (a << 8) | ((b >> 16) & 255);
            pixels[target + 1] = (b << 16) | ((c >> 8) & 65_535);
            pixels[target + 2] = (c << 24) | (d & 0x00ff_ffff);
        }

        pixels.copy_within(groups * 4.., groups * 3);
        pixels.truncate(count - groups);
        pixels.shrink_to_fit();

        Self {
            words: pixels,
            pixels: count,
        }
    }

    /// Retained backing bytes, including any spare allocator capacity.
    pub fn retained_bytes(&self) -> usize {
        self.words.capacity() * size_of::<u32>()
    }

    /// Read one pixel as opaque ARGB, in the original raster order.
    pub fn pixel(&self, index: usize) -> u32 {
        assert!(index < self.pixels);
        let group = index / 4;
        let source = group * 3;

        if group == self.pixels / 4 {
            return self.words[source + index % 4];
        }

        let word = &self.words[source..][..3];

        0xff00_0000
            | match index % 4 {
                0 => word[0] >> 8,
                1 => ((word[0] & 255) << 16) | (word[1] >> 16),
                2 => ((word[1] & 65_535) << 8) | (word[2] >> 24),
                _ => word[2] & 0x00ff_ffff,
            }
    }

    /// Read the original pixels without allocating an unpacked raster.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        (0..self.pixels).map(|index| self.pixel(index))
    }

    /// Restore the original pixels from back to front in the same vector.
    pub fn into_pixels(self) -> Vec<u32> {
        let Self { mut words, pixels } = self;
        let groups = pixels / 4;
        words.reserve_exact(pixels - words.len());
        words.resize(pixels, 0);
        words.copy_within(groups * 3..pixels - groups, groups * 4);

        for group in (0..groups).rev() {
            let source = group * 3;
            let target = group * 4;
            let a = words[source];
            let b = words[source + 1];
            let c = words[source + 2];
            words[target] = 0xff00_0000 | (a >> 8);
            words[target + 1] = 0xff00_0000 | ((a & 255) << 16) | (b >> 16);
            words[target + 2] = 0xff00_0000 | ((b & 65_535) << 8) | (c >> 24);
            words[target + 3] = 0xff00_0000 | (c & 0x00ff_ffff);
        }

        words
    }
}
