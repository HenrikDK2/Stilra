// Separable Gaussian on an output-aligned grid. Keep fractional channels until
// the final bilinear reconstruction into cached rows.
type Pixel = [u8; 4];
type Linear = [f32; 3];
pub const TILE: i32 = 128;

pub struct Grid {
    pub scale: i32,
    sigma: f32,
    reach: i32,
}

impl Grid {
    pub fn new(radius: u16) -> Self {
        let mut scale = 1;

        while scale * 12 <= i32::from(radius) {
            scale *= 2;
        }

        let sigma = f32::from(radius) / (2 * scale) as f32;
        // Cell averaging and linear reconstruction contribute variance too.
        let sigma = (sigma * sigma - if scale > 1 { 0.25 } else { 0.0 })
            .max(0.0)
            .sqrt();

        Self {
            scale,
            sigma,
            reach: (3.5 * sigma).ceil() as i32,
        }
    }

    pub fn halo(&self) -> i32 {
        (self.reach + 2) * self.scale
    }

    /// Gaussian sigma in grid cells.
    pub fn sigma(&self) -> f32 {
        self.sigma
    }

    /// Kernel half-width in grid cells.
    pub fn reach(&self) -> i32 {
        self.reach
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn tile(
        &self,
        (x, y): (i32, i32),
        row_step: i32,
        repeated: bool,
        columns: std::ops::Range<i32>,
        mut sample: impl FnMut(i32, i32) -> Pixel,
    ) -> Vec<Pixel> {
        let rows = if repeated {
            1
        } else {
            TILE / row_step + i32::from(row_step > 1)
        };

        if self.reach == 0 {
            return (0..TILE * rows)
                .map(|i| sample(x + i % TILE, y + i / TILE))
                .collect();
        }

        let scale = self.scale;
        // Only `columns` of the tile are filled; the rest stays zero.
        let base_x = (x + columns.start).div_euclid(scale) * scale;
        let base_y = y.div_euclid(scale) * scale;
        let cols = (x + columns.end - 1 - base_x) / scale + 2;
        let height = (y + (rows - 1) * row_step - base_y) / scale + 2;
        let n = self.reach;
        let mut kernel: Vec<_> = (-n..=n)
            .map(|k| (-0.5 * (k as f32 / self.sigma).powi(2)).exp())
            .collect();
        let sum: f32 = kernel.iter().sum();

        for weight in &mut kernel {
            *weight /= sum;
        }

        let mut horizontal = Vec::new();
        let mut source = Vec::new();
        let vertical = if repeated { 0..1 } else { -n..height + n };

        for j in vertical {
            source.clear();

            for i in -n..cols + n {
                let sx = base_x + i * scale;
                let sy = base_y + j * scale;

                let p = if scale == 1 {
                    let [b, g, r, _] = sample(sx, sy);
                    [b.into(), g.into(), r.into()]
                } else {
                    // Symmetric quarter-cell quadrature. Pixel centers are integers.
                    let d = scale / 4;
                    let a = sample(sx - d - 1, sy - d - 1);
                    let b = sample(sx + d, sy - d - 1);
                    let c = sample(sx - d - 1, sy + d);
                    let e = sample(sx + d, sy + d);
                    std::array::from_fn(|k| {
                        (u16::from(a[k]) + u16::from(b[k]) + u16::from(c[k]) + u16::from(e[k]))
                            as f32
                            * 0.25
                    })
                };
                source.push(p);
            }

            horizontal.extend(
                source
                    .windows(kernel.len())
                    .map(|samples| convolve(samples.iter(), &kernel)),
            );
        }

        let cols = cols as usize;
        let mut grid = Vec::with_capacity(cols * height as usize);

        if repeated {
            grid.extend_from_slice(&horizontal);
            grid.extend_from_slice(&horizontal);
        } else {
            grid.resize(cols * height as usize, [0.0; 3]);

            for (row_index, row) in grid.chunks_exact_mut(cols).enumerate() {
                for (offset, weight) in kernel.iter().enumerate() {
                    let start = (row_index + offset) * cols;
                    let source = &horizontal[start..start + cols];

                    for (result, sample) in
                        row.as_flattened_mut().iter_mut().zip(source.as_flattened())
                    {
                        *result += sample * weight;
                    }
                }
            }
        }

        let mut out = vec![[0; 4]; (rows * TILE) as usize];
        let center = if scale > 1 { 0.5 } else { 0.0 };
        let mut top = [[255; 4]; TILE as usize];
        let mut bottom = top;
        let mut last = -2;
        let expand = |row: i32, dst: &mut [Pixel]| {
            let start = row as usize * cols;
            let grid_row = &grid[start..start + cols];

            for (i, dst) in dst
                .iter_mut()
                .enumerate()
                .take(columns.end as usize)
                .skip(columns.start as usize)
            {
                let px = x - base_x + i as i32;
                let [a, b] = grid_row[(px / scale) as usize..]
                    .first_chunk::<2>()
                    .unwrap();
                let fx = ((px % scale) as f32 + center) / scale as f32;

                for k in 0..3 {
                    dst[k] = (a[k] + (b[k] - a[k]) * fx + 0.5) as u8;
                }
            }
        };

        for (j, dest) in out
            .as_chunks_mut::<{ TILE as usize }>()
            .0
            .iter_mut()
            .enumerate()
        {
            let py = y + j as i32 * row_step - base_y;
            let row = py / scale;

            if row != last {
                if row == last + 1 {
                    std::mem::swap(&mut top, &mut bottom);
                } else {
                    expand(row, &mut top);
                }

                expand(row + 1, &mut bottom);
                last = row;
            }

            let fy = ((((py % scale) as f32 + center) / scale as f32) * 256.0) as u16;

            let bytes = columns.start as usize * 4..columns.end as usize * 4;

            for ((d, &a), &b) in dest.as_flattened_mut()[bytes.clone()]
                .iter_mut()
                .zip(&top.as_flattened()[bytes.clone()])
                .zip(&bottom.as_flattened()[bytes])
            {
                *d = ((u16::from(a) * (256 - fy) + u16::from(b) * fy + 128) >> 8) as u8;
            }
        }

        out
    }
}

fn convolve<'a>(pixels: impl Iterator<Item = &'a Linear>, weights: &[f32]) -> Linear {
    let mut result = [0.0; 3];

    for (p, w) in pixels.zip(weights) {
        for k in 0..3 {
            result[k] += p[k] * w;
        }
    }

    result
}
