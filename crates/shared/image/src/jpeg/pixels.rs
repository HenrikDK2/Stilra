use super::*;

impl Decoder {
    pub(super) fn finish(mut self) -> R<Image> {
        if self.comps.is_empty() {
            return Err("missing JPEG frame");
        }
        for c in &mut self.comps {
            if c.last[0] < 0 || self.quant[c.q].contains(&0) {
                return Err("missing JPEG component data");
            }
            for block in &mut c.blocks {
                c.samples.push(idct(block, &self.quant[c.q], &self.matrix));
            }
            c.blocks = Vec::new();
        }
        let (w, h) = (self.w, self.h);
        let mut pixels = vec![0; w * h];
        let rotated = self.orientation >= 5;
        let width = if rotated { h } else { w };
        for y in 0..h {
            for x in 0..w {
                let at = |i: usize| {
                    let c = &self.comps[i];
                    let u = x * c.h / self.mx;
                    let v = y * c.v / self.my;
                    i32::from(c.samples[v / 8 * c.stride + u / 8][v % 8 * 8 + u % 8])
                };
                let l = at(0);
                let (r, g, b) = if self.comps.len() == 1 {
                    (l, l, l)
                } else if self.rgb {
                    (l, at(1), at(2))
                } else {
                    let (u, v) = (at(1) - 128, at(2) - 128);
                    (
                        l + ((91881 * v + 32768) >> 16),
                        l - ((22554 * u + 46802 * v + 32768) >> 16),
                        l + ((116130 * u + 32768) >> 16),
                    )
                };
                let (dx, dy) = match self.orientation {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (h - 1 - y, x),
                    7 => (h - 1 - y, w - 1 - x),
                    8 => (y, w - 1 - x),
                    _ => (x, y),
                };
                pixels[dy * width + dx] = 0xff000000
                    | ((r.clamp(0, 255) as u32) << 16)
                    | ((g.clamp(0, 255) as u32) << 8)
                    | b.clamp(0, 255) as u32;
            }
        }
        Ok(Image {
            width,
            height: if rotated { w } else { h },
            pixels,
        })
    }
}

pub(super) fn matrix() -> [[f64; 8]; 8] {
    std::array::from_fn(|x| {
        std::array::from_fn(|u| {
            let norm = if u == 0 {
                std::f64::consts::FRAC_1_SQRT_2
            } else {
                1.
            };
            0.5 * norm * ((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / 16.).cos()
        })
    })
}
pub(super) fn idct(block: &[i32; 64], quant: &[u16; 64], matrix: &[[f64; 8]; 8]) -> [u8; 64] {
    if block[1..].iter().all(|&v| v == 0) {
        let dc = matrix[0][0] * f64::from(block[0]) * f64::from(quant[0]);
        return [(128. + matrix[0][0] * dc).round().clamp(0., 255.) as u8; 64];
    }
    let mut out = [0; 64];
    let mut temp = [[0.; 8]; 8];
    for (v, row) in temp.iter_mut().enumerate() {
        for (x, m) in matrix.iter().enumerate() {
            row[x] = m
                .iter()
                .enumerate()
                .map(|(u, &f)| f * f64::from(block[v * 8 + u]) * f64::from(quant[v * 8 + u]))
                .sum();
        }
    }
    for (y, m) in matrix.iter().enumerate() {
        for x in 0..8 {
            let val: f64 = m.iter().enumerate().map(|(v, f)| f * temp[v][x]).sum();
            out[y * 8 + x] = (128. + val).round().clamp(0., 255.) as u8;
        }
    }
    out
}
