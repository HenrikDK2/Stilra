use super::Brush;
use crate::{Rect, Rgba, text::Style};

/// Round account picture: a decoded image blended into physical pixels, else a placeholder
/// silhouette or an initial on a highlight disc.
///
/// ```
/// use stilra_ui::{Rect, widgets::Avatar};
/// let mut pixels = vec![0; 4 * 4];
/// Avatar::blend(&mut pixels, 4, Rect::new(0, 0, 4, 4), &[0xff00_ff00; 4], 2, 1.0);
/// assert_eq!(pixels[5], 0xff00_ff00);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Avatar {
    rect: Rect,
    alpha: f32,
}

impl Avatar {
    pub fn new(rect: Rect) -> Self {
        Self { rect, alpha: 1.0 }
    }

    /// Fade the avatar (0..=1), for entries leaving the carousel.
    pub fn opacity(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    /// Silhouette shown while an account has no picture.
    pub fn paint_placeholder(self, brush: &mut Brush) {
        let theme = brush.theme;
        let (tile, alpha) = (self.rect, self.alpha);
        let radius = tile.width / 2;
        let stroke = (tile.width / 42).max(1);
        brush
            .painter
            .fill(tile, radius, fade(theme.highlight, alpha));
        brush
            .painter
            .ring(tile, radius, stroke, fade(theme.border, alpha));
        let head_side = (tile.width * 22 / 100).max(1);
        let head = tile.place(head_side, head_side, 0.5, 0.33);
        let shoulders = tile.place((tile.width * 40 / 100).max(1), head_side, 0.5, 0.69);
        let ink = fade(theme.text2, alpha);
        brush.painter.ring(head, head.width / 2, stroke, ink);
        brush
            .painter
            .ring(shoulders, shoulders.height / 2, stroke, ink);
    }

    /// First letter of `name` on a highlight disc.
    pub fn paint_initial(self, brush: &mut Brush, name: &str, style: Style) {
        let theme = brush.theme;
        let mut initial = [0; 4];
        let letter = name.chars().next().unwrap_or('?').encode_utf8(&mut initial);
        brush
            .painter
            .fill(self.rect, self.rect.width / 2, theme.highlight);
        brush.caption(letter, style, self.rect, theme.text1);
    }

    /// Resample a `side` x `side` picture into the rounded physical-pixel tile `rect` of a
    /// `stride`-wide buffer.
    pub fn blend(
        pixels: &mut [u32],
        stride: usize,
        rect: Rect,
        picture: &[u32],
        side: usize,
        opacity: f32,
    ) {
        if stride == 0 || rect.is_empty() || picture.len() != side * side {
            return;
        }

        let output = Rect::new(0, 0, stride as i32, (pixels.len() / stride) as i32);
        let clip = rect.intersection(output);
        let radius = rect.width.min(rect.height) as f32 / 2.0;
        let inside = (radius - 0.5).powi(2);
        let outside = (radius + 0.5).powi(2);

        for row in clip.y..clip.bottom() {
            let y = row - rect.y;
            let source_y = y as usize * side / rect.height as usize;
            let dy = (radius - y.min(rect.height - 1 - y) as f32 - 0.5)
                .max(0.0)
                .powi(2);
            let row_start = row as usize * stride;

            for column in clip.x..clip.right() {
                let x = column - rect.x;
                let source_x = x as usize * side / rect.width as usize;
                let dx = (radius - x.min(rect.width - 1 - x) as f32 - 0.5).max(0.0);
                let distance = dx * dx + dy;

                if distance < outside {
                    let top = picture[source_y * side + source_x];
                    let below = &mut pixels[row_start + column as usize];
                    *below = if distance <= inside && opacity == 1.0 {
                        top
                    } else if distance <= inside {
                        mix(*below, top, opacity)
                    } else {
                        mix(*below, top, (radius + 0.5 - distance.sqrt()) * opacity)
                    };
                }
            }
        }
    }
}

/// `color` with its alpha scaled by `alpha`.
pub(crate) fn fade(mut color: Rgba, alpha: f32) -> Rgba {
    color.alpha = (f32::from(color.alpha) * alpha).round() as u8;
    color
}

/// `top` over `bottom` by `cover`, both opaque.
fn mix(bottom: u32, top: u32, cover: f32) -> u32 {
    let channel = |shift: u32| {
        let over = (top >> shift & 255) as f32;
        let under = (bottom >> shift & 255) as f32;

        ((over * cover + under * (1.0 - cover)) as u32) << shift
    };

    0xff00_0000 | channel(16) | channel(8) | channel(0)
}
