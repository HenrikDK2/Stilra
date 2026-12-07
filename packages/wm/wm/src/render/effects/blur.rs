// Separable Gaussian on an output-aligned grid. Keep fractional channels until
// the final bilinear reconstruction into cached rows.
use std::cell::Cell;

mod frame;
pub(crate) use frame::FrameBlur;

type Pixel = [u8; 4];
type Linear = [f32; 3];
pub const TILE: i32 = 128;

// The grid keeps sigma below 6, so ceil(3.5 * sigma) is at most 21.
const MAX_KERNEL_WIDTH: usize = 43;
type Weights = [f32; MAX_KERNEL_WIDTH];

thread_local! {
    static LAST_KERNEL: Cell<Option<(u32, Weights)>> = const { Cell::new(None) };
}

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

    /// Full-screen filtering uses a coarse grid at higher radii to bound work.
    pub(crate) fn overview(amount: f32) -> Self {
        let scale = 4;
        let cells = 8.0 * amount / scale as f32;
        let sigma = (cells * cells - 0.25).max(0.025).sqrt();

        let reach = if sigma < 0.25 {
            0
        } else {
            (3.5 * sigma).ceil() as i32
        };

        Self {
            scale,
            sigma,
            reach,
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
        let weights = self.weights();
        let kernel = &weights[..(2 * n + 1) as usize];

        let vertical = if repeated { 0..1 } else { -n..height + n };
        let mut horizontal = vec![[0.0; 3]; vertical.len() * cols as usize];
        let mut source = Vec::with_capacity((cols + 2 * n) as usize);

        for (j, row) in vertical.zip(horizontal.chunks_exact_mut(cols as usize)) {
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

            convolve_row(row, &source, kernel);
        }

        let cols = cols as usize;
        let mut grid = Vec::with_capacity(cols * height as usize);

        if repeated {
            grid.extend_from_slice(&horizontal);
            grid.extend_from_slice(&horizontal);
        } else {
            let (first, rest) = kernel.split_first().unwrap();

            for row_index in 0..height as usize {
                let start = row_index * cols;
                grid.extend(
                    horizontal[start..start + cols]
                        .iter()
                        .map(|sample| [sample[0] * first, sample[1] * first, sample[2] * first]),
                );
                let row = grid[start..start + cols].as_flattened_mut();

                for (offset, weight) in rest.iter().enumerate() {
                    let start = (row_index + offset + 1) * cols;
                    let source = &horizontal[start..start + cols];

                    for (result, sample) in row.iter_mut().zip(source.as_flattened()) {
                        *result += sample * weight;
                    }
                }
            }
        }

        let mut out = vec![[0; 4]; (rows * TILE) as usize];
        let center = if scale > 1 { 0.5 } else { 0.0 };
        let columns = columns.start as usize..columns.end as usize;
        let mut phases = [(0, 0.0); TILE as usize];

        for (column, phase) in phases
            .iter_mut()
            .enumerate()
            .take(columns.end)
            .skip(columns.start)
        {
            let px = x - base_x + column as i32;
            *phase = (
                (px / scale) as usize,
                ((px % scale) as f32 + center) / scale as f32,
            );
        }

        let bytes = columns.start * 4..columns.end * 4;
        let mut top = [[255; 4]; TILE as usize];
        let mut bottom = top;
        let mut last = -2;
        let expand = |row: i32, dst: &mut [Pixel]| {
            let start = row as usize * cols;
            let grid_row = &grid[start..start + cols];

            let phases = &phases[columns.clone()];

            for (dst, &(index, fx)) in dst[columns.clone()].iter_mut().zip(phases) {
                let [a, b] = grid_row[index..].first_chunk::<2>().unwrap();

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

            for ((d, &a), &b) in dest.as_flattened_mut()[bytes.clone()]
                .iter_mut()
                .zip(&top.as_flattened()[bytes.clone()])
                .zip(&bottom.as_flattened()[bytes.clone()])
            {
                *d = ((u16::from(a) * (256 - fy) + u16::from(b) * fy + 128) >> 8) as u8;
            }
        }

        out
    }

    fn weights(&self) -> Weights {
        let sigma = self.sigma.to_bits();
        LAST_KERNEL.with(|last| {
            if let Some((cached_sigma, weights)) = last.get()
                && cached_sigma == sigma
            {
                return weights;
            }

            let mut weights = [0.0; MAX_KERNEL_WIDTH];
            let kernel = &mut weights[..(2 * self.reach + 1) as usize];

            for (tap, weight) in (-self.reach..=self.reach).zip(kernel.iter_mut()) {
                *weight = (-0.5 * (tap as f32 / self.sigma).powi(2)).exp();
            }

            let sum: f32 = kernel.iter().sum();

            for weight in kernel {
                *weight /= sum;
            }

            last.set(Some((sigma, weights)));
            weights
        })
    }
}

fn convolve_row(row: &mut [Linear], source: &[Linear], weights: &[f32]) {
    let columns = row.len();
    let row = row.as_flattened_mut();

    // Accumulate in the original tap order while exposing adjacent channels
    // and columns to the vectorizer.
    for (offset, weight) in weights.iter().enumerate() {
        let samples = source[offset..offset + columns].as_flattened();

        for (result, sample) in row.iter_mut().zip(samples) {
            *result += sample * weight;
        }
    }
}
