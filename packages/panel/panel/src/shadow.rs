use stilra_color::Rgba;
use stilra_raster::{Canvas, Color, FillRule, Mask, Path, Shadow};

/// Retained coverage outside the rounded glass. Keep the glass interior transparent
/// to the compositor so changing its opacity never reveals an underlying black fill.
#[derive(Default)]
pub struct RailShadow {
    blur: Shadow,
    outside: Option<Mask>,
}

impl RailShadow {
    pub fn draw(&mut self, canvas: &mut Canvas<'_>, height: i32, scale: i32, color: Rgba) {
        if color.alpha == 0 {
            return;
        }

        let coverage = self.outside.get_or_insert_with(|| {
            let width = 72 * scale;
            let height = height * scale;
            let radius = (20 * scale) as f32;
            let sigma = 25 * scale;
            let padding = 3 * sigma;
            let mut outline = Path::new();
            outline.rounded_rect(
                padding as f32,
                padding as f32,
                width as f32,
                height as f32,
                [radius; 4],
            );
            let blurred = self.blur.get(
                (width + 2 * padding) as usize,
                (height + 2 * padding) as usize,
                &outline,
                sigma as f32,
            );
            outline.clear();
            outline.rounded_rect(0., 0., width as f32, height as f32, [radius; 4]);

            let mut cutout = Mask::new(width as usize, height as usize);
            cutout.fill(&outline, FillRule::NonZero);

            for (row, pixels) in cutout.pixels.chunks_exact_mut(width as usize).enumerate() {
                let source_y = row + (padding - 18 * scale) as usize;
                let start = source_y * blurred.width + padding as usize;

                for (pixel, &shadow) in pixels.iter_mut().zip(&blurred.pixels[start..]) {
                    *pixel = ((u16::from(255 - *pixel) * u16::from(shadow) + 127) / 255) as u8;
                }
            }

            cutout
        });
        canvas.composite(coverage, 0, 0, Color::from(color));
    }
}
