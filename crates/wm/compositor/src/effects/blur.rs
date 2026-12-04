// Three separable boxes on an output-aligned grid. Each pass transposes its
// result so both axes use contiguous running sums.
type Pixel = [u8; 4];

fn pass(src: &[Pixel], dst: &mut [Pixel], side: usize, radius: usize) {
    let count = (2 * radius + 1) as u32;
    for (y, row) in src.chunks_exact(side).enumerate() {
        let mut sum = [0u32; 3];
        for i in 0..=2 * radius {
            let p = row[i.saturating_sub(radius).min(side - 1)];
            for c in 0..3 {
                sum[c] += u32::from(p[c]);
            }
        }
        for x in 0..side {
            let left = row[x.saturating_sub(radius)];
            let right = row[(x + radius + 1).min(side - 1)];
            let out = &mut dst[x * side + y];
            for c in 0..3 {
                out[c] = ((sum[c] + count / 2) / count) as u8;
                sum[c] = sum[c] + u32::from(right[c]) - u32::from(left[c]);
            }
        }
    }
}

pub const TILE: i32 = 128;

pub struct Grid {
    pub scale: i32,
    boxes: [usize; 3],
}

impl Grid {
    pub fn new(radius: u16, quality: i32) -> Self {
        let mut scale = quality.min(u32::from(radius).max(1).next_power_of_two() as i32);
        while i32::from(radius) / scale > 16 {
            scale *= 2;
        }
        let target = (f64::from(radius) / (2.0 * f64::from(scale))).powi(2);
        let small = (((1.0 + 4.0 * target).sqrt() - 1.0) / 2.0).floor() as usize;
        let variance = |r: usize| (r * (r + 1)) as f64 / 3.0;
        let larger = ((target - 3.0 * variance(small)) / (variance(small + 1) - variance(small)))
            .round()
            .clamp(0.0, 3.0) as usize;
        let boxes = std::array::from_fn(|i| small + usize::from(i < larger));
        Self { scale, boxes }
    }

    pub fn halo(&self) -> i32 {
        (self.boxes.iter().sum::<usize>() as i32 + 2) * self.scale
    }

    pub fn tile(
        &self,
        x: i32,
        y: i32,
        row_step: i32,
        antialias: bool,
        mut sample: impl FnMut(i32, i32) -> Pixel,
    ) -> Vec<Pixel> {
        let pad = self.boxes.iter().sum::<usize>() + 1;
        let side = TILE.div_euclid(self.scale) as usize + 2 * pad + 2;
        let base_x = x & !(self.scale - 1);
        let base_y = y & !(self.scale - 1);
        let mut grid = Vec::with_capacity(side * side);
        for j in 0..side {
            for i in 0..side {
                let sx = base_x + (i as i32 - pad as i32) * self.scale;
                let sy = base_y + (j as i32 - pad as i32) * self.scale;
                let pixel = if self.scale > 1 && antialias {
                    let mut p = [255; 4];
                    let delta = (self.scale / 4).max(1);
                    let corners = [
                        sample(sx - delta, sy - delta),
                        sample(sx + delta, sy - delta),
                        sample(sx - delta, sy + delta),
                        sample(sx + delta, sy + delta),
                    ];
                    for c in 0..3 {
                        p[c] =
                            ((corners.iter().map(|q| u16::from(q[c])).sum::<u16>() + 2) / 4) as u8;
                    }
                    p
                } else {
                    sample(sx, sy)
                };
                grid.push(pixel);
            }
        }
        if self.boxes[0] != 0 {
            let mut scratch = vec![[255; 4]; grid.len()];
            for radius in self.boxes.into_iter().filter(|r| *r > 0) {
                pass(&grid, &mut scratch, side, radius);
                pass(&scratch, &mut grid, side, radius);
            }
        }
        let row_step = row_step as usize;
        let mut output =
            vec![[255; 4]; TILE as usize * (TILE as usize / row_step + usize::from(row_step > 1))];
        let shift = self.scale.trailing_zeros();
        let mask = self.scale - 1;
        for (row, dst) in output
            .as_chunks_mut::<{ TILE as usize }>()
            .0
            .iter_mut()
            .enumerate()
        {
            let y = y + (row * row_step) as i32;
            let index = (pad + ((y - base_y) >> shift) as usize) * side + pad;
            let fy = y & mask;
            for (col, pixel) in dst.iter_mut().enumerate() {
                let x = x + col as i32;
                let idx = index + ((x - base_x) >> shift) as usize;
                let fx = x & mask;
                for c in 0..3 {
                    let mix = |n: usize| {
                        i32::from(grid[n][c])
                            + (((i32::from(grid[n + 1][c]) - i32::from(grid[n][c])) * fx
                                + self.scale / 2)
                                >> shift)
                    };
                    let left = mix(idx);
                    pixel[c] =
                        (left + (((mix(idx + side) - left) * fy + self.scale / 2) >> shift)) as u8;
                }
            }
        }
        output
    }
}
