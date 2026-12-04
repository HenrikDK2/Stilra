use crate::Mask;
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}
impl Rect {
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    pub(crate) fn intersect(self, b: Self) -> Self {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        let right = self
            .x
            .saturating_add_unsigned(self.width)
            .min(b.x.saturating_add_unsigned(b.width));
        let bottom = self
            .y
            .saturating_add_unsigned(self.height)
            .min(b.y.saturating_add_unsigned(b.height));
        Self::new(
            x,
            y,
            right.saturating_sub(x).max(0) as u32,
            bottom.saturating_sub(y).max(0) as u32,
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);
impl Color {
    pub fn from_rgba(rgba: u32) -> Self {
        let a = rgba & 255;
        let channel = |shift: u32| (((rgba >> shift) & 255) * a + 127) / 255;
        Self(a << 24 | channel(24) << 16 | channel(16) << 8 | channel(8))
    }
    pub(crate) fn over(self, dst: &mut u32, coverage: u8) {
        let scale = |v: u32, a: u32| (v * a + 127) / 255;
        let src = self.0;
        let c = u32::from(coverage);
        let inv = 255 - scale(src >> 24, c);
        let mut out = 0;
        for shift in [0, 8, 16, 24] {
            out |= (scale((src >> shift) & 255, c) + scale((*dst >> shift) & 255, inv)).min(255)
                << shift;
        }
        *dst = out;
    }
}
pub struct Canvas<'a> {
    pub(crate) icons: crate::Icon,
    pub(crate) pixels: &'a mut [u32],
    pub(crate) stride: usize,
    bounds: Rect,
    pub(crate) clip: Rect,
}
impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: u32, height: u32, stride: usize) -> Self {
        assert!(
            stride >= width as usize && pixels.len() / stride.max(1) >= height as usize
                || width == 0
        );
        let bounds = Rect::new(0, 0, width, height);
        Self {
            pixels,
            stride,
            bounds,
            clip: bounds,
            icons: Default::default(),
        }
    }
    pub fn set_clip(&mut self, clip: Rect) {
        self.clip = self.bounds.intersect(clip);
    }
    pub fn composite(&mut self, mask: &Mask, x: i32, y: i32, color: Color) {
        let area = self
            .clip
            .intersect(Rect::new(x, y, mask.width as u32, mask.height as u32));
        for dy in area.y..area.y + area.height as i32 {
            let width = area.width as usize;
            if width == 0 {
                return;
            }
            let start = dy as usize * self.stride + area.x as usize;
            let source = (dy - y) as usize * mask.width + (area.x - x) as usize;
            let dst = &mut self.pixels[start..start + width];
            let coverage = &mask.pixels[source..source + width];
            for (dst, coverage) in dst.chunks_mut(32).zip(coverage.chunks(32)) {
                if coverage == &[0; 32][..coverage.len()] {
                    continue;
                }
                if coverage == &[255; 32][..coverage.len()] {
                    blend_solid(dst, color);
                } else {
                    for (pixel, &alpha) in dst.iter_mut().zip(coverage) {
                        if alpha != 0 {
                            color.over(pixel, alpha);
                        }
                    }
                }
            }
        }
    }
}

// Each 16-bit lane holds one channel product. Bias and fold implement
// round(product / 255) exactly without division.
fn blend_solid(dst: &mut [u32], color: Color) {
    let inverse = 255 - (color.0 >> 24);
    if inverse == 0 {
        dst.fill(color.0);
        return;
    }
    const LANES: u32 = 0x00ff00ff;
    let scale = |pair: u32| {
        let product = (pair & LANES) * inverse + 0x00800080;
        ((product + ((product >> 8) & LANES)) >> 8) & LANES
    };
    if color.0.to_be_bytes()[1..]
        .iter()
        .all(|&channel| u32::from(channel) <= 255 - inverse)
    {
        for pixel in dst {
            *pixel = color.0 + (scale(*pixel) | (scale(*pixel >> 8) << 8));
        }
        return;
    }
    for pixel in dst {
        color.over(pixel, 255);
    }
}
