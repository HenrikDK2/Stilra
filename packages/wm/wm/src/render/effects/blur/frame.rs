//! Separable filtering for a complete, already composited desktop.

use super::{Grid, Linear, Pixel};
use stilra_sys::opacity::{Backdrop, blend};
use wm_core::layout::Rect;

#[derive(Default)]
pub(crate) struct FrameBlur {
    source: Vec<Linear>,
    horizontal: Vec<Linear>,
    vertical: Vec<Linear>,
    top: Vec<Pixel>,
    bottom: Vec<Pixel>,
    mixed: Vec<Pixel>,
}

impl FrameBlur {
    pub fn apply(
        &mut self,
        frame: &mut [u8],
        stride: usize,
        bounds: Rect,
        grid: &Grid,
        (shade, mix): (f32, f32),
    ) {
        let w = bounds.w as usize;
        let h = bounds.h as usize;
        let start = bounds.y as usize * stride + bounds.x as usize;
        let scale = grid.scale as usize;
        let columns = w.div_ceil(scale);
        let rows = h.div_ceil(scale);
        let frame = frame.as_chunks_mut::<4>().0;
        self.source.resize(columns * rows, [0.0; 3]);
        self.horizontal.resize(columns * rows, [0.0; 3]);
        self.vertical.resize(columns * rows, [0.0; 3]);

        for (cell_y, row) in self.source.chunks_exact_mut(columns).enumerate() {
            let y = cell_y * scale;
            let height = (h - y).min(scale);

            for (cell_x, target) in row.iter_mut().enumerate() {
                let x = cell_x * scale;
                let width = (w - x).min(scale);
                let offset = start + y * stride + x;
                *target = average(&frame[offset..], stride, width, height);
            }
        }

        self.filter(grid, columns, rows, 1.0 - shade / mix);
        self.expand(
            frame,
            (start, stride),
            (w, h),
            columns,
            (scale, (mix * 100.0).round() as u8),
        );
    }

    fn filter(&mut self, grid: &Grid, width: usize, height: usize, light: f32) {
        let weights = grid.weights();
        let reach = grid.reach as usize;
        let kernel = &weights[..reach * 2 + 1];

        for (source, target) in self
            .source
            .chunks_exact(width)
            .zip(self.horizontal.chunks_exact_mut(width))
        {
            for (x, pixel) in target.iter_mut().enumerate() {
                let mut sum = [0.0; 3];

                for (offset, weight) in kernel.iter().enumerate() {
                    let value = source[(x + offset).saturating_sub(reach).min(width - 1)];

                    for k in 0..3 {
                        sum[k] += value[k] * weight;
                    }
                }

                *pixel = sum;
            }
        }

        for (y, target) in self.vertical.chunks_exact_mut(width).enumerate() {
            target.fill([0.0; 3]);

            for (offset, weight) in kernel.iter().enumerate() {
                let row = (y + offset).saturating_sub(reach).min(height - 1) * width;
                let source = &self.horizontal[row..row + width];

                for (dst, src) in target
                    .as_flattened_mut()
                    .iter_mut()
                    .zip(source.as_flattened())
                {
                    *dst += src * (*weight * light);
                }
            }
        }
    }

    fn expand(
        &mut self,
        frame: &mut [Pixel],
        (start, stride): (usize, usize),
        (w, h): (usize, usize),
        columns: usize,
        (scale, opacity): (usize, u8),
    ) {
        let cells = self.vertical.chunks_exact(columns);
        let expand = |source: &[Linear], target: &mut [Pixel]| {
            for (x, pixel) in target.iter_mut().enumerate() {
                let (cell, phase) = cell_at(x, scale);
                let a = source[cell];
                let b = source[(cell + 1).min(columns - 1)];
                *pixel = std::array::from_fn(|k| {
                    if k == 3 {
                        255
                    } else {
                        (a[k] + (b[k] - a[k]) * (phase as f32 / 256.0) + 0.5) as u8
                    }
                });
            }
        };

        self.top.resize(w, [0; 4]);
        self.bottom.resize(w, [0; 4]);
        self.mixed.resize(w, [0; 4]);
        let mut current = usize::MAX;

        for y in 0..h {
            let (cell, phase) = cell_at(y, scale);

            if cell != current {
                if current.checked_add(1) == Some(cell) {
                    std::mem::swap(&mut self.top, &mut self.bottom);
                } else {
                    expand(cells.clone().nth(cell).unwrap(), &mut self.top);
                }

                expand(
                    cells.clone().nth((cell + 1).min(cells.len() - 1)).unwrap(),
                    &mut self.bottom,
                );
                current = cell;
            }

            let offset = start + y * stride;
            let row = &mut frame[offset..offset + w];

            let target: &mut [Pixel] = if opacity < 100 {
                &mut self.mixed
            } else {
                &mut *row
            };
            stilra_sys::bilinear::blend_rows(
                target.as_flattened_mut(),
                self.top.as_flattened(),
                self.bottom.as_flattened(),
                phase as u8,
            );

            if opacity < 100 {
                blend(row, &self.mixed, Backdrop::Frame, opacity, false);
            }
        }
    }
}

fn average(frame: &[Pixel], stride: usize, width: usize, height: usize) -> Linear {
    let mut sum = [0u32; 3];

    for row in frame.chunks(stride).take(height) {
        for pixel in &row[..width] {
            for channel in 0..3 {
                sum[channel] += u32::from(pixel[channel]);
            }
        }
    }

    sum.map(|value| value as f32 / (width * height) as f32)
}

fn cell_at(pixel: usize, scale: usize) -> (usize, usize) {
    let offset = (pixel * 256).saturating_sub((scale - 1) * 128) / scale;
    (offset / 256, offset % 256)
}
