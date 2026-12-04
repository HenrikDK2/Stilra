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
    pub radius: usize,
}

impl Grid {
    pub fn new(radius: u16, quality: i32) -> Self {
        let mut scale = quality.min(u32::from(radius).max(1).next_power_of_two() as i32);
        while i32::from(radius) / scale > 16 {
            scale *= 2;
        }
        Self {
            scale,
            radius: ((i32::from(radius) + scale) / (2 * scale)) as usize,
        }
    }

    pub fn halo(&self) -> i32 {
        (self.radius as i32 * 3 + 2) * self.scale
    }

    pub fn tile(&self, x: i32, y: i32, mut sample: impl FnMut(i32, i32) -> Pixel) -> Vec<Pixel> {
        let pad = self.radius * 3 + 1;
        let side = TILE.div_euclid(self.scale) as usize + 2 * pad + 2;
        let mut grid = Vec::with_capacity(side * side);
        for j in 0..side {
            for i in 0..side {
                grid.push(sample(
                    x + (i as i32 - pad as i32) * self.scale,
                    y + (j as i32 - pad as i32) * self.scale,
                ));
            }
        }
        if self.radius != 0 {
            let mut scratch = vec![[255; 4]; grid.len()];
            for _ in 0..3 {
                pass(&grid, &mut scratch, side, self.radius);
                pass(&scratch, &mut grid, side, self.radius);
            }
        }
        let mut output = Vec::with_capacity((TILE * TILE) as usize);
        for j in 0..TILE {
            for i in 0..TILE {
                let idx =
                    (pad + (j / self.scale) as usize) * side + pad + (i / self.scale) as usize;
                let (fx, fy) = (i % self.scale, j % self.scale);
                let mut pixel = [255; 4];
                for c in 0..3 {
                    let mix = |n: usize| {
                        i32::from(grid[n][c]) * (self.scale - fx) + i32::from(grid[n + 1][c]) * fx
                    };
                    let den = i64::from(self.scale).pow(2);
                    pixel[c] = ((i64::from(mix(idx)) * i64::from(self.scale - fy)
                        + i64::from(mix(idx + side)) * i64::from(fy)
                        + den / 2)
                        / den) as u8;
                }
                output.push(pixel);
            }
        }
        output
    }
}
