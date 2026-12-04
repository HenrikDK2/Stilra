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
            for dx in area.x..area.x + area.width as i32 {
                color.over(
                    &mut self.pixels[dy as usize * self.stride + dx as usize],
                    mask.pixels[(dy - y) as usize * mask.width + (dx - x) as usize],
                );
            }
        }
    }
}
