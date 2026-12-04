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
        let workers = if self.orientation == 1 && pixels.len() >= 4 * 1024 * 1024 {
            std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
        } else {
            1
        };
        if workers == 1 {
            self.pack_rows(&mut pixels, 0, h, width);
        } else {
            let band = h.div_ceil(workers);
            let decoder = &self;
            std::thread::scope(|scope| {
                let (first, rest) = pixels.split_at_mut((w * band).min(w * h));
                for (i, dst) in rest.chunks_mut(w * band).enumerate() {
                    let start = (i + 1) * band;
                    crate::spawn_worker(
                        scope,
                        Box::new(move || {
                            decoder.pack_rows(dst, start, (start + band).min(h), width)
                        }),
                    )
                    .map_err(|_| "cannot start JPEG row worker")?;
                }
                decoder.pack_rows(first, 0, band, width);
                Ok(())
            })?;
        }
        Ok(Image {
            width,
            height: if rotated { w } else { h },
            pixels,
        })
    }

    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    fn pack_rows(&self, pixels: &mut [u32], start: usize, end: usize, width: usize) {
        let (w, h) = (self.w, self.h);
        let mut rows: Vec<_> = self.comps.iter().map(|_| vec![0u8; w]).collect();
        let mut scratch = vec![0; if self.orientation == 1 { 0 } else { w }];
        for y in start..end {
            for (c, row) in self.comps.iter().zip(&mut rows) {
                let v = y * c.v / self.my;
                if y == start || v != (y - 1) * c.v / self.my {
                    c.expand_row(row, self.mx, v);
                }
            }
            let out = if self.orientation == 1 {
                &mut pixels[(y - start) * w..(y - start + 1) * w]
            } else {
                scratch.as_mut_slice()
            };
            match rows.as_slice() {
                [luma] => {
                    for (dst, &l) in out.iter_mut().zip(luma) {
                        *dst = u32::from_be_bytes([255, l, l, l]);
                    }
                }
                [rs, gs, bs] if self.rgb => {
                    for (((dst, &r), &g), &b) in out.iter_mut().zip(rs).zip(gs).zip(bs) {
                        *dst = u32::from_be_bytes([255, r, g, b]);
                    }
                }
                [ls, us, vs] => {
                    for (((dst, &l), &u), &v) in out.iter_mut().zip(ls).zip(us).zip(vs) {
                        let (l, u, v) = (i32::from(l), i32::from(u) - 128, i32::from(v) - 128);
                        let r = l + ((91881 * v + 32768) >> 16);
                        let g = l - ((22554 * u + 46802 * v + 32768) >> 16);
                        let b = l + ((116130 * u + 32768) >> 16);
                        *dst = u32::from_be_bytes([
                            255,
                            r.clamp(0, 255) as u8,
                            g.clamp(0, 255) as u8,
                            b.clamp(0, 255) as u8,
                        ]);
                    }
                }
                _ => unreachable!("JPEG frame validates component count"),
            }
            for (x, &pixel) in scratch.iter().enumerate() {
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
                pixels[dy * width + dx] = pixel;
            }
        }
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

fn sample(value: f64) -> u8 {
    let shifted = (128. + value).clamp(0., 255.);
    let whole = shifted as u8;
    whole + u8::from(shifted - f64::from(whole) >= 0.5)
}

pub(super) fn idct(block: &[i32; 64], quant: &[u16; 64], matrix: &[[f64; 8]; 8]) -> [u8; 64] {
    if block[1..].iter().all(|&v| v == 0) {
        let dc = matrix[0][0] * f64::from(block[0]) * f64::from(quant[0]);
        return [sample(matrix[0][0] * dc); 64];
    }
    let mut out = [0; 64];
    let mut temp = [[0.; 8]; 8];
    let mut constant_rows = true;
    for (v, row) in temp.iter_mut().enumerate() {
        if block[v * 8 + 1..v * 8 + 8].iter().all(|&n| n == 0) {
            row.fill(matrix[0][0] * f64::from(block[v * 8]) * f64::from(quant[v * 8]));
            continue;
        }
        constant_rows = false;
        for (x, m) in matrix.iter().enumerate() {
            row[x] = m
                .iter()
                .enumerate()
                .map(|(u, &f)| f * f64::from(block[v * 8 + u]) * f64::from(quant[v * 8 + u]))
                .sum();
        }
    }
    for (y, m) in matrix.iter().enumerate() {
        if constant_rows {
            let val: f64 = m.iter().enumerate().map(|(v, f)| f * temp[v][0]).sum();
            out[y * 8..y * 8 + 8].fill(sample(val));
            continue;
        }
        for x in 0..8 {
            let val: f64 = m.iter().enumerate().map(|(v, f)| f * temp[v][x]).sum();
            out[y * 8 + x] = sample(val);
        }
    }
    out
}

impl Component {
    fn expand_row(&self, out: &mut [u8], mx: usize, v: usize) {
        let start = v / 8 * self.stride;
        let blocks = &self.samples[start..start + self.stride];
        let offset = v % 8 * 8;
        if self.h == mx {
            for (chunk, block) in out.chunks_mut(8).zip(blocks) {
                chunk.copy_from_slice(&block[offset..offset + chunk.len()]);
            }
        } else if self.h * 2 == mx {
            for (chunk, block) in out.chunks_mut(16).zip(blocks) {
                for (pair, &sample) in chunk.chunks_mut(2).zip(&block[offset..offset + 8]) {
                    pair.fill(sample);
                }
            }
        } else {
            for (x, dst) in out.iter_mut().enumerate() {
                let u = x * self.h / mx;
                *dst = blocks[u / 8][offset + u % 8];
            }
        }
    }
}
