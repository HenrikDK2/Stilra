use crate::{Canvas, Color, Mask, Path, Rect, path::Command};

/// Retained shadow for one panel surface. Placement and tint belong to the canvas.
#[derive(Default)]
pub struct Shadow {
    mask: Mask,
    commands: Vec<Command>,
    sigma: Option<f32>,
}

impl Shadow {
    pub fn get(&mut self, width: usize, height: usize, outline: &Path, sigma: f32) -> &Mask {
        if self.mask.width != width
            || self.mask.height != height
            || self.sigma != Some(sigma)
            || self.commands != outline.commands
        {
            self.mask.resize(width, height);
            self.mask.shadow(outline, sigma);
            self.commands.clone_from(&outline.commands);
            self.sigma = Some(sigma);
        }
        &self.mask
    }
}

impl Mask {
    /// Build a shadow for an outline in mask-local coordinates. Leave padding
    /// for the blur, then offset the cached mask when compositing.
    pub fn shadow(&mut self, outline: &crate::Path, sigma: f32) {
        self.fill(outline, crate::FillRule::NonZero);
        self.blur(sigma);
    }

    /// Blur A8 coverage in place. Use transparent padding of at least three
    /// radii around the outline, then composite at the desired shadow offset.
    pub fn blur(&mut self, sigma: f32) {
        if self.width == 0 || self.height == 0 || sigma <= 0. {
            return;
        }
        self.temp.resize(self.pixels.len(), 0);
        self.sums.resize(self.width, 0u64);
        // Three odd box widths chosen to match Gaussian variance.
        let ideal = (4. * sigma * sigma + 1.).sqrt();
        let lower = ((ideal as usize).saturating_sub(1) / 2).min(i32::MAX as usize / 4);
        let width = (2 * lower + 1) as f32;
        let small = ((3. * (width + 2.).powi(2) - 3. - 12. * sigma * sigma) / (4. * width + 4.))
            .round() as usize;
        for pass in 0..3 {
            let r = lower + usize::from(pass >= small);
            if r == 0 {
                continue;
            }
            let n = (2 * r + 1) as u64;
            // For short boxes, rounding the reciprocal up cannot change the
            // quotient: the product error stays below one remainder unit.
            let reciprocal = (1u64 << 32).div_ceil(n);
            let average = |sum: u64| {
                let biased = sum + n / 2;
                if n <= 511 {
                    ((biased * reciprocal) >> 32) as u8
                } else {
                    (biased / n) as u8
                }
            };
            for y in 0..self.height {
                let start = y * self.width;
                let row = &self.pixels[start..start + self.width];
                if y > 0 && row == &self.pixels[start - self.width..start] {
                    self.temp.copy_within(start - self.width..start, start);
                    continue;
                }
                let dst = &mut self.temp[start..start + self.width];
                let mut sum: u64 = row.iter().take(r).map(|&v| v as u64).sum();
                for (x, p) in dst.iter_mut().enumerate() {
                    if let Some(&v) = row.get(x + r) {
                        sum += v as u64;
                    }
                    *p = average(sum);
                    if x >= r {
                        sum -= row[x - r] as u64;
                    }
                }
            }
            self.sums.fill(0);
            for row in self.temp.chunks_exact(self.width).take(r) {
                for (s, &v) in self.sums.iter_mut().zip(row) {
                    *s += v as u64;
                }
            }
            for y in 0..self.height {
                let start = y * self.width;
                if y > r && y + r < self.height {
                    let entering = (y + r) * self.width;
                    let leaving = (y - r - 1) * self.width;
                    if self.temp[entering..entering + self.width]
                        == self.temp[leaving..leaving + self.width]
                    {
                        self.pixels.copy_within(start - self.width..start, start);
                        continue;
                    }
                }
                if y > r {
                    let leaving = (y - r - 1) * self.width;
                    for (s, &v) in self.sums.iter_mut().zip(&self.temp[leaving..]) {
                        *s -= v as u64;
                    }
                }
                if y + r < self.height {
                    let start = (y + r) * self.width;
                    for (s, &v) in self.sums.iter_mut().zip(&self.temp[start..]) {
                        *s += v as u64;
                    }
                }
                let start = y * self.width;
                for (p, &s) in self.pixels[start..].iter_mut().zip(&self.sums) {
                    *p = average(s);
                }
            }
        }
    }
}

impl Canvas<'_> {
    /// Bilinear source-over from tightly packed straight ARGB (shared-image).
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn blit(&mut self, src: &[u32], w: usize, h: usize, dst: Rect) {
        if w == 0 || h == 0 {
            return;
        }
        assert!(src.len() / w >= h);
        let clip = self.clip.intersect(dst);
        let axis = |p: i32, start: i32, len: u32, source: usize| {
            let f = (((p as f64 - start as f64 + 0.5) * source as f64 / len as f64) - 0.5)
                .clamp(0., source as f64 - 1.);
            (f as usize, (f as usize + 1).min(source - 1), f.fract())
        };
        for y in clip.y..clip.y + clip.height as i32 {
            let (y0, y1, fy) = axis(y, dst.y, dst.height, h);
            for x in clip.x..clip.x + clip.width as i32 {
                let (x0, x1, fx) = axis(x, dst.x, dst.width, w);
                let samples = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
                    .map(|(x, y)| Color::from_rgba(src[y * w + x].rotate_left(8)).0);
                let mut pixel = 0;
                for shift in [0, 8, 16, 24] {
                    let [a, b, c, d] = samples.map(|v| ((v >> shift) & 255u32) as f64);
                    let top = a + (b - a) * fx;
                    let bottom = c + (d - c) * fx;
                    pixel |= ((top + (bottom - top) * fy).round() as u32) << shift;
                }
                Color(pixel).over(&mut self.pixels[y as usize * self.stride + x as usize], 255);
            }
        }
    }
}
