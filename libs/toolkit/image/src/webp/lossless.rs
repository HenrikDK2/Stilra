//! VP8L image stream and reversible transforms.

use super::INVALID;
use crate::{Error, dimensions};

mod entropy;
mod prefix;

struct Bits<'a> {
    bytes: &'a [u8],
    buffered: u32,
    count: usize,
}

impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            buffered: 0,
            count: 0,
        }
    }

    fn read(&mut self, count: usize) -> Result<usize, Error> {
        while self.count < count {
            let (&byte, rest) = self.bytes.split_first().ok_or(INVALID)?;
            self.buffered |= u32::from(byte) << self.count;
            self.count += 8;
            self.bytes = rest;
        }

        let value = self.buffered & ((1 << count) - 1);
        self.buffered >>= count;
        self.count -= count;

        Ok(value as usize)
    }
}

pub(super) fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    if bytes.first() != Some(&0x2f) {
        return Err(INVALID);
    }

    let mut bits = Bits::new(bytes.get(1..5).ok_or(INVALID)?);
    let width = bits.read(14)? + 1;
    let height = bits.read(14)? + 1;

    if bits.read(4)? > 1 {
        return Err(INVALID);
    }

    Ok((width, height))
}

enum Transform {
    Predict {
        shift: usize,
        map: Vec<u32>,
    },
    Color {
        shift: usize,
        map: Vec<u32>,
    },
    Green,
    Palette {
        width: usize,
        shift: usize,
        colors: Vec<u32>,
    },
}

pub(super) fn decode(bytes: &[u8], mut width: usize, height: usize) -> Result<Vec<u32>, Error> {
    let mut bits = Bits::new(bytes);
    let mut transforms = Vec::new();
    let mut seen = [false; 4];

    while bits.read(1)? != 0 {
        let kind = bits.read(2)?;

        if std::mem::replace(&mut seen[kind], true) {
            return Err(INVALID);
        }

        let transform = match kind {
            0 | 1 => {
                let shift = bits.read(3)? + 2;
                let map = entropy::decode(
                    &mut bits,
                    width.div_ceil(1 << shift),
                    height.div_ceil(1 << shift),
                    false,
                )?;

                if kind == 0 {
                    if map.iter().any(|pixel| (pixel >> 8) & 255 > 13) {
                        return Err(INVALID);
                    }

                    Transform::Predict { shift, map }
                } else {
                    Transform::Color { shift, map }
                }
            }
            2 => Transform::Green,
            _ => {
                let count = bits.read(8)? + 1;
                let mut colors = entropy::decode(&mut bits, count, 1, false)?;

                let shift = match count {
                    1..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };

                for index in 1..count {
                    colors[index] = add(colors[index], colors[index - 1]);
                }

                colors.resize(256, 0);
                let original = width;
                width = width.div_ceil(1 << shift);
                Transform::Palette {
                    width: original,
                    shift,
                    colors,
                }
            }
        };

        transforms.push(transform);
    }

    let mut pixels = entropy::decode(&mut bits, width, height, true)?;

    for transform in transforms.into_iter().rev() {
        match transform {
            Transform::Predict { shift, map } => predict(&mut pixels, width, shift, &map),
            Transform::Color { shift, map } => color(&mut pixels, width, shift, &map),
            Transform::Green => {
                for pixel in &mut pixels {
                    let [alpha, red, green, blue] = pixel.to_be_bytes();
                    *pixel = u32::from_be_bytes([
                        alpha,
                        red.wrapping_add(green),
                        green,
                        blue.wrapping_add(green),
                    ]);
                }
            }
            Transform::Palette {
                width: original,
                shift,
                colors,
            } => {
                let channel_bits = 8 >> shift;
                let mask = (1 << channel_bits) - 1;
                let count = dimensions(original, height)?;
                pixels
                    .try_reserve_exact(count - pixels.len())
                    .map_err(|_| INVALID)?;
                pixels.resize(count, 0);

                for row in (0..height).rev() {
                    for x in (0..original).rev() {
                        let packed = pixels[row * width + (x >> shift)] >> 8;
                        let offset = (x & ((1 << shift) - 1)) * channel_bits;
                        pixels[row * original + x] = colors[((packed >> offset) & mask) as usize];
                    }
                }

                width = original;
            }
        }
    }

    Ok(pixels)
}

fn add(left: u32, right: u32) -> u32 {
    let high = (left >> 8 & 0x00ff00ff) + (right >> 8 & 0x00ff00ff);
    let low = (left & 0x00ff00ff) + (right & 0x00ff00ff);

    ((high & 0x00ff00ff) << 8) | (low & 0x00ff00ff)
}

fn average(left: u32, right: u32) -> u32 {
    (left & right) + (((left ^ right) & 0xfefefefe) >> 1)
}

fn predict(pixels: &mut [u32], width: usize, shift: usize, map: &[u32]) {
    let map_width = width.div_ceil(1 << shift);

    for index in 0..pixels.len() {
        let x = index % width;
        let y = index / width;

        let prediction = if index == 0 {
            0xff000000
        } else if y == 0 {
            pixels[index - 1]
        } else if x == 0 {
            pixels[index - width]
        } else {
            let mode = (map[(y >> shift) * map_width + (x >> shift)] >> 8) & 255;
            predictor(
                mode,
                pixels[index - 1],
                pixels[index - width],
                pixels[index - width - 1],
                pixels[index - width + 1],
            )
        };

        pixels[index] = add(pixels[index], prediction);
    }
}

fn predictor(mode: u32, left: u32, top: u32, corner: u32, right: u32) -> u32 {
    match mode {
        0 => 0xff000000,
        1 => left,
        2 => top,
        3 => right,
        4 => corner,
        5 => average(average(left, right), top),
        6 => average(left, corner),
        7 => average(left, top),
        8 => average(corner, top),
        9 => average(top, right),
        10 => average(average(left, corner), average(top, right)),
        11 => {
            let corner = corner.to_be_bytes();
            let distance = |pixel: u32| -> u32 {
                pixel
                    .to_be_bytes()
                    .into_iter()
                    .zip(corner)
                    .map(|(a, b)| u32::from(a.abs_diff(b)))
                    .sum()
            };

            if distance(top) < distance(left) {
                left
            } else {
                top
            }
        }
        _ => {
            let left = if mode == 12 { left } else { average(left, top) };
            let left = left.to_be_bytes().map(i32::from);
            let top = top.to_be_bytes().map(i32::from);
            let corner = corner.to_be_bytes().map(i32::from);

            u32::from_be_bytes(std::array::from_fn(|i| {
                let delta = if mode == 12 {
                    top[i] - corner[i]
                } else {
                    (left[i] - corner[i]) / 2
                };
                (left[i] + delta).clamp(0, 255) as u8
            }))
        }
    }
}

fn color(pixels: &mut [u32], width: usize, shift: usize, map: &[u32]) {
    let map_width = width.div_ceil(1 << shift);
    let delta =
        |factor: u8, value: u8| ((i32::from(factor as i8) * i32::from(value as i8)) >> 5) as u8;

    for (row, pixels) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in pixels.iter_mut().enumerate() {
            let [_, red_to_blue, green_to_blue, green_to_red] =
                map[(row >> shift) * map_width + (x >> shift)].to_be_bytes();
            let [alpha, red, green, blue] = pixel.to_be_bytes();
            let red = red.wrapping_add(delta(green_to_red, green));
            let blue = blue
                .wrapping_add(delta(green_to_blue, green))
                .wrapping_add(delta(red_to_blue, red));
            *pixel = u32::from_be_bytes([alpha, red, green, blue]);
        }
    }
}
