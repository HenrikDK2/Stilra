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
    for y in 0..dh {
        for x in 0..dw {
            let mut rgb = [0.; 3];
            for (sy, wy) in ay.taps(y) {
                for (sx, wx) in ax.taps(x) {
                    let p = composite(im.pixels[sy * sw + sx], color);
                    for (ch, acc) in rgb.iter_mut().enumerate() {
                        *acc += f64::from(p >> (ch * 8) & 255) * wy * wx;
                    }
                }
            }
            dst[(y + (h - dh) / 2) * w + x + (w - dw) / 2] = 0xff000000
                | (rgb[2].round() as u32) << 16
                | (rgb[1].round() as u32) << 8
                | rgb[0].round() as u32;
        }
    }
    Ok(dst)
}
