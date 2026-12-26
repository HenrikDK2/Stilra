/// A captured frame, XRGB8888.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub pixels: Vec<u8>,
}

impl Frame {
    pub(crate) fn bgr(&self, x: u32, y: u32) -> Option<[u8; 3]> {
        if x >= self.width || y >= self.height || self.width.checked_mul(4)? > self.stride {
            return None;
        }

        let at = (y as usize)
            .checked_mul(self.stride as usize)?
            .checked_add(x as usize * 4)?;
        let pixel = self.pixels.get(at..at.checked_add(4)?)?;
        Some([pixel[0], pixel[1], pixel[2]])
    }
}

#[test]
fn samples_respect_row_boundaries_and_dimensions() {
    let frame = Frame {
        width: 1,
        height: 2,
        stride: 8,
        pixels: (0..16).collect(),
    };
    assert_eq!(frame.bgr(0, 1), Some([8, 9, 10]));
    assert_eq!(frame.bgr(1, 0), None);
    assert_eq!(frame.bgr(0, 2), None);
    assert_eq!(Frame { stride: 3, ..frame }.bgr(0, 0), None);
}
