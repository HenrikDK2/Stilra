use crate::{Error, Image, dimensions};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
    Solid,
}

struct Axis {
    input: usize,
    ratio: f64,
    offset: f64,
}

impl Axis {
    // Each tap's weight is its share of a box for reduction, or a linear tent for enlargement.
    fn taps(&self, out: usize) -> impl Iterator<Item = (usize, f64)> {
        let start = out as f64 * self.ratio + self.offset;
        let reducing = self.ratio >= 1.;
        let left = if reducing {
            start
        } else {
            start + (self.ratio - 1.) * 0.5
        };
        let end = if reducing {
            (left + self.ratio).ceil() as i64
        } else {
            left.floor() as i64 + 2
        };
        (left.floor() as i64..end).map(move |i| {
            let weight = if reducing {
                ((left + self.ratio).min(i as f64 + 1.) - left.max(i as f64)) / self.ratio
            } else {
                1. - (left - i as f64).abs()
            };
            (i.clamp(0, self.input as i64 - 1) as usize, weight)
        })
    }
}

fn composite(p: u32, bg: u32) -> u32 {
    let a = p >> 24;
    if a == 255 {
        return p;
    }
    let c = |s: u32| (((p >> s & 255) * a + (bg >> s & 255) * (255 - a) + 127) / 255) << s;
    0xff000000 | c(16) | c(8) | c(0)
}

pub fn render(
    image: Option<&Image>,
    w: usize,
    h: usize,
    mode: Mode,
    color: u32,
) -> Result<Vec<u32>, Error> {
    let mut dst = vec![color | 0xff000000; dimensions(w, h)?];
    if mode == Mode::Solid {
        return Ok(dst);
    }
    let im = image.ok_or("missing source image")?;
    let (sw, sh) = (im.width, im.height);
    if dimensions(sw, sh)? != im.pixels.len() {
        return Err("invalid source raster");
    }
    if mode == Mode::Tile || mode == Mode::Center {
        let center = mode == Mode::Center;
        let (dw, dh) = if center {
            (w.min(sw), h.min(sh))
        } else {
            (w, h)
        };
        for y in 0..dh {
            let sy = if center { y + (sh - dh) / 2 } else { y % sh };
            for x in 0..dw {
                let sx = if center { x + (sw - dw) / 2 } else { x % sw };
                dst[(y + (h - dh) / 2) * w + x + (w - dw) / 2] =
                    composite(im.pixels[sy * sw + sx], color);
            }
        }
        return Ok(dst);
    }
    let (rx, ry) = (sw as f64 / w as f64, sh as f64 / h as f64);
    let (dw, dh) = if mode == Mode::Fit {
        let r = rx.max(ry);
        (
            ((sw as f64 / r).round() as usize).clamp(1, w),
            ((sh as f64 / r).round() as usize).clamp(1, h),
        )
    } else {
        (w, h)
    };
    let axis = |input: usize, output: usize| {
        let ratio = if mode == Mode::Fill {
            rx.min(ry)
        } else {
            input as f64 / output as f64
        };
        Axis {
            input,
            ratio,
            offset: (input as f64 - output as f64 * ratio) * 0.5,
        }
    };
    let ax = axis(sw, dw);
    let ay = axis(sh, dh);
    let raster = Raster { im, color, ax, ay };
    let top = (h - dh) / 2;
    let sub = &mut dst[top * w..(top + dh) * w];
    if dw > 65536 || sw > 65536 {
        for (y, row) in sub.chunks_exact_mut(w).enumerate() {
            for (x, pixel) in row[(w - dw) / 2..][..dw].iter_mut().enumerate() {
                *pixel = raster.exact(x, y);
            }
        }
    } else {
        let mut offsets = Vec::with_capacity(dw + 1);
        let mut taps = Vec::new();
        for x in 0..dw {
            offsets.push(taps.len());
            taps.extend(raster.ax.taps(x));
        }
        offsets.push(taps.len());
        let workers = if dw * dh >= 1024 * 1024 {
            std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
        } else {
            1
        };
        let rows_per_band = dh.div_ceil(workers);
        let band_count = dh.div_ceil(rows_per_band);
        let mut scratch = vec![[0.; 3]; band_count * 2 * dw];
        let mut bands = sub
            .chunks_mut(rows_per_band * w)
            .zip(scratch.chunks_exact_mut(2 * dw));
        let (first, first_scratch) = bands.next().unwrap();
        let complete = std::thread::scope(|scope| {
            let paint = |band: &mut [u32], y, scratch: &mut [[f64; 3]]| {
                raster.rows(band, w, y, &offsets, &taps, scratch)
            };
            for (i, (band, scratch)) in bands.enumerate() {
                let y = (i + 1) * rows_per_band;
                if crate::spawn_worker(scope, Box::new(move || paint(band, y, scratch))).is_err() {
                    return false;
                }
            }
            paint(first, 0, first_scratch);
            true
        });
        if !complete {
            raster.rows(sub, w, 0, &offsets, &taps, &mut scratch[..2 * dw]);
        }
    }
    Ok(dst)
}

struct Raster<'a> {
    im: &'a Image,
    color: u32,
    ax: Axis,
    ay: Axis,
}

fn pack(rgb: [f64; 3]) -> u32 {
    0xff000000
        | ((rgb[2] + 0.5) as u32) << 16
        | ((rgb[1] + 0.5) as u32) << 8
        | (rgb[0] + 0.5) as u32
}

impl Raster<'_> {
    fn exact(&self, x: usize, y: usize) -> u32 {
        let mut rgb = [0.; 3];
        for (sy, wy) in self.ay.taps(y) {
            for (sx, wx) in self.ax.taps(x) {
                let p = composite(self.im.pixels[sy * self.im.width + sx], self.color);
                for (ch, acc) in rgb.iter_mut().enumerate() {
                    *acc += f64::from(p >> (ch * 8) & 255) * wy * wx;
                }
            }
        }
        0xff000000
            | (rgb[2].round() as u32) << 16
            | (rgb[1].round() as u32) << 8
            | rgb[0].round() as u32
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    fn rows(
        &self,
        dst: &mut [u32],
        stride: usize,
        first_y: usize,
        offsets: &[usize],
        taps: &[(usize, f64)],
        scratch: &mut [[f64; 3]],
    ) {
        let width = offsets.len() - 1;
        let (horizontal, sums) = scratch.split_at_mut(width);
        let mut previous = None;
        // A different addition order can affect rounding only near half a unit.
        // Each nonnegative channel sum is bounded by 255; allow for all multiplies and adds.
        let error =
            4096. * f64::EPSILON * (self.ax.ratio.ceil() + 2.) * (self.ay.ratio.ceil() + 2.);
        for (i, dest) in dst.chunks_exact_mut(stride).enumerate() {
            let y = first_y + i;
            sums.fill([0.; 3]);
            for (sy, wy) in self.ay.taps(y) {
                if previous != Some(sy) {
                    let row = &self.im.pixels[sy * self.im.width..][..self.im.width];
                    for (x, sample) in horizontal.iter_mut().enumerate() {
                        let mut rgb = [0.; 3];
                        for &(sx, wx) in &taps[offsets[x]..offsets[x + 1]] {
                            let p = composite(row[sx], self.color);
                            for (ch, acc) in rgb.iter_mut().enumerate() {
                                *acc += f64::from(p >> (ch * 8) & 255) * wx;
                            }
                        }
                        *sample = rgb;
                    }
                    previous = Some(sy);
                }
                for (sum, sample) in sums.iter_mut().zip(horizontal.iter()) {
                    for ch in 0..3 {
                        sum[ch] += sample[ch] * wy;
                    }
                }
            }
            for (x, (&rgb, pixel)) in sums
                .iter()
                .zip(&mut dest[(stride - width) / 2..])
                .enumerate()
            {
                *pixel = if rgb
                    .into_iter()
                    .any(|v| ((v - v as u32 as f64) - 0.5).abs() <= error)
                {
                    self.exact(x, y)
                } else {
                    pack(rgb)
                };
            }
        }
    }
}
