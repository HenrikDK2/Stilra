//! Premultiplied ARGB surface and compositing.

use crate::gradient::Shader;

/// Premultiplied ARGB8888 pixels, row-major.
pub struct Pixmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
}

/// What a coverage mask is painted with.
pub enum Source {
    /// Premultiplied color, opacity included.
    Solid(u32),
    Shader(Shader),
}

impl Pixmap {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize],
        }
    }

    /// Source-over of `source` through `coverage`, one byte per pixel.
    pub fn paint(&mut self, coverage: &[u8], source: &Source) {
        let width = self.width as usize;

        for (index, (&amount, pixel)) in coverage.iter().zip(&mut self.pixels).enumerate() {
            if amount == 0 {
                continue;
            }

            let color = match source {
                Source::Solid(color) => *color,
                Source::Shader(shader) => shader.color_at(index % width, index / width),
            };

            blend(pixel, color, u32::from(amount));
        }
    }

    /// Source-over of `layer`, scaled by `opacity` and by the optional `clip` coverage.
    pub fn draw_layer(&mut self, layer: &Pixmap, opacity: f32, clip: Option<&[u8]>) {
        let factor = (opacity.clamp(0., 1.) * 255.).round() as u32;

        for (index, (&color, pixel)) in layer.pixels.iter().zip(&mut self.pixels).enumerate() {
            if color == 0 {
                continue;
            }

            let coverage = clip.map_or(255, |clip| u32::from(clip[index]));
            blend(pixel, color, (coverage * factor + 127) / 255);
        }
    }
}

fn scale(value: u32, factor: u32) -> u32 {
    (value * factor + 127) / 255
}

/// Source-over of a premultiplied `source` weighted by `coverage` (0 to 255).
fn blend(destination: &mut u32, source: u32, coverage: u32) {
    if coverage == 255 && source >> 24 == 255 {
        *destination = source;

        return;
    }

    let inverse_alpha = 255 - scale(source >> 24, coverage);
    let mut blended = 0;

    for shift in [0, 8, 16, 24] {
        let from_source = scale((source >> shift) & 255, coverage);
        let from_destination = scale((*destination >> shift) & 255, inverse_alpha);
        blended |= (from_source + from_destination).min(255) << shift;
    }

    *destination = blended;
}
