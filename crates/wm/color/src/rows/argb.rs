use super::{Input, Rows, convert_spans};

impl Rows {
    /// Preserve surface coverage in a premultiplied 8-bit destination image.
    pub fn argb8888(&self, src: &[u32], dst: &mut [u32], alpha: bool) {
        assert_eq!(src.len(), dst.len());
        let convert = |p: u32| {
            let (input, a) = if alpha {
                let a = if self.decode.len() == 1024 {
                    (p >> 30) * 85
                } else {
                    p >> 24
                };
                (Input::ArgbOver([0.; 3]), a)
            } else {
                (Input::Xrgb, 255)
            };
            let [r, g, b] = self
                .pixel(p, input, true)
                .map(|v| (v * a as f32).round() as u32);
            a << 24 | r << 16 | g << 8 | b
        };
        convert_spans(src, dst, convert, |src, dst| {
            for (&p, d) in src.iter().zip(dst) {
                *d = convert(p);
            }
        });
    }
}
