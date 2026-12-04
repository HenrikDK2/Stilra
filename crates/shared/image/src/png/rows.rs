use super::{Error, Header};

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (a, b, c) = (i32::from(a), i32::from(b), i32::from(c));
    let (pa, pb, pc) = ((b - c).abs(), (a - c).abs(), (a + b - 2 * c).abs());
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

pub(super) fn unfilter(
    line: &mut [u8],
    prev: &[u8],
    stride: usize,
    filter: u8,
) -> Result<(), Error> {
    let row = line.len();
    match filter {
        0 => (),
        1 => {
            for i in stride..row {
                line[i] = line[i].wrapping_add(line[i - stride]);
            }
        }
        2 => {
            for (dst, above) in line.iter_mut().zip(prev) {
                *dst = dst.wrapping_add(*above);
            }
        }
        3 | 4 => {
            for i in 0..row {
                let (a, c) = if i >= stride {
                    (line[i - stride], prev[i - stride])
                } else {
                    (0, 0)
                };
                let b = prev[i];
                let predictor = if filter == 3 {
                    a.midpoint(b)
                } else {
                    paeth(a, b, c)
                };
                line[i] = line[i].wrapping_add(predictor);
            }
        }
        _ => return Err("invalid PNG filter"),
    }
    Ok(())
}

impl Header {
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub(super) fn write_row(
        &self,
        pixels: &mut [u32],
        line: &[u8],
        dx: usize,
        plte: &[u8],
        trns: &[u8],
    ) -> Result<(), Error> {
        if self.kind == 2 && self.depth == 8 && trns.is_empty() && dx == 1 {
            for (dst, &[r, g, b]) in pixels.iter_mut().zip(line.as_chunks::<3>().0) {
                *dst = u32::from_be_bytes([255, r, g, b]);
            }
            return Ok(());
        }
        for (i, dst) in pixels.iter_mut().step_by(dx).enumerate() {
            let sample = |ch: usize| {
                let k = i * self.channels + ch;
                match self.depth {
                    16 => u16::from_be_bytes([line[k * 2], line[k * 2 + 1]]),
                    8 => u16::from(line[k]),
                    d => u16::from((line[k * d / 8] >> (8 - d - k * d % 8)) & ((1 << d) - 1)),
                }
            };
            let byte = |v: u16| {
                if self.depth == 16 {
                    u32::from(v >> 8)
                } else {
                    u32::from(v) * 255 / ((1 << self.depth) - 1)
                }
            };
            let key = |i: usize| u16::from_be_bytes([trns[i * 2], trns[i * 2 + 1]]);
            let v = sample(0);
            let (r, g, b, a) = match self.kind {
                0 | 4 => {
                    let a = if self.kind == 4 {
                        byte(sample(1))
                    } else if !trns.is_empty() && v == key(0) {
                        0
                    } else {
                        255
                    };
                    (byte(v), byte(v), byte(v), a)
                }
                3 => {
                    let k = usize::from(v);
                    if k >= plte.len() / 3 {
                        return Err("invalid palette index");
                    }
                    (
                        u32::from(plte[k * 3]),
                        u32::from(plte[k * 3 + 1]),
                        u32::from(plte[k * 3 + 2]),
                        u32::from(*trns.get(k).unwrap_or(&255)),
                    )
                }
                _ => {
                    let g = sample(1);
                    let b = sample(2);
                    let a = if self.kind == 6 {
                        byte(sample(3))
                    } else if !trns.is_empty() && v == key(0) && g == key(1) && b == key(2) {
                        0
                    } else {
                        255
                    };
                    (byte(v), byte(g), byte(b), a)
                }
            };
            *dst = (a << 24) | (r << 16) | (g << 8) | b;
        }
        Ok(())
    }
}
