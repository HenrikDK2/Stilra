use super::{
    filter::Strength,
    headers::{DC, HORIZONTAL, Modes, TRUE_MOTION, VERTICAL},
    residual::{Residual, inverse_dct},
};

pub(super) struct Plane {
    pub samples: Vec<u8>,
    pub stride: usize,
}

pub(super) struct Planes {
    y: Plane,
    chroma_blue: Plane,
    chroma_red: Plane,
}

impl Planes {
    pub(super) fn new(columns: usize, rows: usize) -> Self {
        Self {
            y: Plane::new(columns * 16, rows * 16),
            chroma_blue: Plane::new(columns * 8, rows * 8),
            chroma_red: Plane::new(columns * 8, rows * 8),
        }
    }

    pub(super) fn reconstruct(
        &mut self,
        col: usize,
        row: usize,
        modes: &Modes,
        residual: &Residual,
    ) {
        let x = col * 16;
        let y = row * 16;

        if modes.small {
            let top_right = self.y.top_right(x, y);

            for block in 0..16 {
                let bx = x + block % 4 * 4;
                let by = y + block / 4 * 4;
                self.y.predict_small(bx, by, modes.luma[block], top_right);
                self.y.add(bx, by, residual.y[block]);
            }
        } else {
            self.y.predict(x, y, 16, modes.luma[0]);
            self.y.add_blocks(x, y, 4, &residual.y);
        }

        for (plane, coefficients) in [
            (&mut self.chroma_blue, &residual.chroma_blue),
            (&mut self.chroma_red, &residual.chroma_red),
        ] {
            plane.predict(col * 8, row * 8, 8, modes.chroma);
            plane.add_blocks(col * 8, row * 8, 2, coefficients);
        }
    }

    pub(super) fn filter(&mut self, columns: usize, strengths: &[Strength], simple: bool) {
        for (index, strength) in strengths.iter().enumerate() {
            let col = index % columns;
            let row = index / columns;
            strength.apply(&mut self.y, col, row, 16, simple);

            if !simple {
                strength.apply(&mut self.chroma_blue, col, row, 8, false);
                strength.apply(&mut self.chroma_red, col, row, 8, false);
            }
        }
    }

    pub(super) fn argb(&self, width: usize, height: usize, alpha: Option<&[u8]>) -> Vec<u32> {
        let mut pixels = Vec::with_capacity(width * height);
        let chroma_width = width.div_ceil(2);
        let chroma_height = height.div_ceil(2);

        for y in 0..height {
            let row = y / 2;

            let adjacent_row = if y % 2 == 0 {
                row.saturating_sub(1)
            } else {
                (row + 1).min(chroma_height - 1)
            };

            for x in 0..width {
                let col = x / 2;

                let adjacent_col = if x % 2 == 0 {
                    col.saturating_sub(1)
                } else {
                    (col + 1).min(chroma_width - 1)
                };
                let chroma = |plane: &Plane| {
                    let near = 3 * plane.sample(col, row) + plane.sample(adjacent_col, row);
                    let far = 3 * plane.sample(col, adjacent_row)
                        + plane.sample(adjacent_col, adjacent_row);
                    (3 * near + far + 8) >> 4
                };

                let scaled = |sample, coefficient| (sample * coefficient) >> 8;
                let luma = scaled(self.y.sample(x, y), 19077);
                let u = chroma(&self.chroma_blue);
                let v = chroma(&self.chroma_red);
                let red = clip((luma + scaled(v, 26149) - 14234) >> 6);
                let green = clip((luma - scaled(u, 6419) - scaled(v, 13320) + 8708) >> 6);
                let blue = clip((luma + scaled(u, 33050) - 17685) >> 6);
                let alpha = alpha.map_or(255, |alpha| alpha[pixels.len()]);
                pixels.push(u32::from_be_bytes([alpha, red, green, blue]));
            }
        }

        pixels
    }
}

impl Plane {
    fn new(stride: usize, height: usize) -> Self {
        Self {
            samples: vec![0; stride * height],
            stride,
        }
    }

    fn sample(&self, x: usize, y: usize) -> i32 {
        i32::from(self.samples[y * self.stride + x])
    }

    fn top(&self, x: usize, y: usize) -> i32 {
        if y == 0 { 127 } else { self.sample(x, y - 1) }
    }

    fn left(&self, x: usize, y: usize) -> i32 {
        if x == 0 { 129 } else { self.sample(x - 1, y) }
    }

    fn corner(&self, x: usize, y: usize) -> i32 {
        if y == 0 { 127 } else { self.left(x, y - 1) }
    }

    fn top_right(&self, x: usize, y: usize) -> [i32; 4] {
        if x + 16 == self.stride {
            [self.top(x + 15, y); 4]
        } else {
            std::array::from_fn(|i| self.top(x + 16 + i, y))
        }
    }

    fn predict(&mut self, x: usize, y: usize, size: usize, mode: usize) {
        let mut top = [0; 16];
        let mut left = [0; 16];

        for i in 0..size {
            top[i] = self.top(x + i, y);
            left[i] = self.left(x, y + i);
        }

        let corner = self.corner(x, y);

        let dc = if mode == DC && (x != 0 || y != 0) {
            let sum = if x == 0 {
                0
            } else {
                left[..size].iter().sum::<i32>()
            } + if y == 0 {
                0
            } else {
                top[..size].iter().sum::<i32>()
            };
            let count = size as i32 * (i32::from(x != 0) + i32::from(y != 0));
            (sum + count / 2) / count
        } else {
            128
        };

        for (row, left) in left.into_iter().take(size).enumerate() {
            let start = (y + row) * self.stride + x;
            let output = &mut self.samples[start..start + size];

            for (dest, top) in output.iter_mut().zip(top) {
                *dest = clip(match mode {
                    VERTICAL => top,
                    HORIZONTAL => left,
                    TRUE_MOTION => left + top - corner,
                    _ => dc,
                });
            }
        }
    }

    fn predict_small(&mut self, x: usize, y: usize, mode: usize, top_right: [i32; 4]) {
        let mut top: [i32; 8] = std::array::from_fn(|i| self.top((x + i).min(self.stride - 1), y));
        let left: [i32; 4] = std::array::from_fn(|i| self.left(x, y + i));
        let corner = self.corner(x, y);

        if x % 16 == 12 {
            top[4..].copy_from_slice(&top_right);
        }

        let dc = (top[..4].iter().sum::<i32>() + left.iter().sum::<i32>() + 4) >> 3;
        let border = |i: i32| border(i, corner, &top, &left);
        let swapped = |i: i32| super::pixels::border(i, corner, &left, &top);

        for row in 0..4 {
            let start = (y + row) * self.stride + x;

            for col in 0..4 {
                let x = col as i32;
                let y = row as i32;
                let diag = col + row;

                let value = match mode {
                    TRUE_MOTION => left[row] + top[col] - corner,
                    VERTICAL => smooth(border(x), border(x + 1), border(x + 2)),
                    HORIZONTAL => smooth(border(-y), left[row], left[(row + 1).min(3)]),
                    4 => smooth(top[diag], top[diag + 1], top[(diag + 2).min(7)]),
                    5 => smooth(border(x - y - 1), border(x - y), border(x - y + 1)),
                    6 => angled(2 * x - y, border),
                    7 => left_angle(&top, col, row),
                    8 => angled(2 * y - x, swapped),
                    9 => {
                        let start = row + col / 2;
                        let get = |i: usize| left[i.min(3)];

                        if col % 2 == 0 {
                            average(get(start), get(start + 1))
                        } else {
                            smooth(get(start), get(start + 1), get(start + 2))
                        }
                    }
                    _ => dc,
                };

                self.samples[start + col] = clip(value);
            }
        }
    }

    fn add_blocks(&mut self, x: usize, y: usize, columns: usize, blocks: &[[i32; 16]]) {
        for (index, &block) in blocks.iter().enumerate() {
            self.add(x + index % columns * 4, y + index / columns * 4, block);
        }
    }

    fn add(&mut self, x: usize, y: usize, block: [i32; 16]) {
        if block == [0; 16] {
            return;
        }

        let residual = inverse_dct(block);

        for (row, values) in residual.as_chunks::<4>().0.iter().enumerate() {
            let start = (y + row) * self.stride + x;

            for (dest, delta) in self.samples[start..start + 4].iter_mut().zip(values) {
                *dest = clip(i32::from(*dest) + delta);
            }
        }
    }
}

fn border(index: i32, corner: i32, top: &[i32], left: &[i32]) -> i32 {
    match index {
        0 => corner,
        1.. => top[index as usize - 1],
        _ => left[(-index) as usize - 1],
    }
}

fn angled(coordinate: i32, get: impl Fn(i32) -> i32) -> i32 {
    if coordinate >= 0 && coordinate % 2 == 0 {
        let i = coordinate / 2;
        average(get(i), get(i + 1))
    } else {
        let i = if coordinate >= -1 {
            (coordinate + 1) / 2
        } else {
            coordinate + 1
        };
        smooth(get(i - 1), get(i), get(i + 1))
    }
}

fn left_angle(top: &[i32; 8], col: usize, row: usize) -> i32 {
    let index = col + row / 2;

    if col == 3 && row >= 2 {
        let index = row + 2;
        smooth(top[index], top[index + 1], top[index + 2])
    } else if row.is_multiple_of(2) {
        average(top[index], top[index + 1])
    } else {
        smooth(top[index], top[index + 1], top[index + 2])
    }
}

fn average(left: i32, right: i32) -> i32 {
    (left + right + 1) >> 1
}

fn smooth(left: i32, center: i32, right: i32) -> i32 {
    (left + 2 * center + right + 2) >> 2
}

pub(super) fn clip(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}
