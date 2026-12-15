//! Compositor emulation for still images: a desktop backdrop and the backdrop
//! blur that frosted surfaces receive behind a translucent window. The Files
//! window itself paints through the real glass path (`Shapes::begin_frost`).
use stilra_ui::{Painter, Rect, Rgba, Theme};

/// A calm desktop: the theme background with two broad colour fields.
pub fn wallpaper(painter: &mut Painter, theme: &Theme, area: Rect) {
    painter.fill(area, 0, theme.desktop_background);
    let fields = [
        (
            Rect::new(area.x - 200, area.y + 220, 760, 760),
            Rgba::new(0x3a, 0x6e, 0x8f, 0x70),
        ),
        (
            Rect::new(area.right() - 520, area.y - 260, 760, 760),
            Rgba::new(0xb0, 0x6a, 0x2a, 0x58),
        ),
    ];
    for (rect, ink) in fields {
        painter.fill(rect, rect.width / 2, ink);
    }
}

/// Box-blur `rect` (physical pixels) of a `width`-wide buffer three times,
/// approximating the compositor's Gaussian backdrop blur.
pub fn blur(pixels: &mut [u32], width: usize, rect: Rect, radius: usize) {
    let (x0, y0) = (rect.x.max(0) as usize, rect.y.max(0) as usize);
    let (w, h) = (rect.width as usize, rect.height as usize);
    let height = pixels.len() / width;
    let (w, h) = (w.min(width - x0), h.min(height - y0));
    for _ in 0..3 {
        for y in y0..y0 + h {
            let row: Vec<u32> = pixels[y * width + x0..y * width + x0 + w].to_vec();
            pass(&row, &mut pixels[y * width + x0..], 1, radius);
        }
        for x in x0..x0 + w {
            let column: Vec<u32> = (y0..y0 + h).map(|y| pixels[y * width + x]).collect();
            pass(&column, &mut pixels[y0 * width + x..], width, radius);
        }
    }
}

fn pass(source: &[u32], out: &mut [u32], stride: usize, radius: usize) {
    const SHIFTS: [u32; 4] = [0, 8, 16, 24];
    let len = source.len();
    let add = |sum: &mut [u32; 4], pixel: u32, sign: bool| {
        for (slot, shift) in SHIFTS.into_iter().enumerate() {
            let value = (pixel >> shift) & 255;
            sum[slot] = if sign {
                sum[slot] + value
            } else {
                sum[slot] - value
            };
        }
    };
    let mut sum = [0u32; 4];
    for &pixel in &source[..radius.min(len)] {
        add(&mut sum, pixel, true);
    }
    for i in 0..len {
        if i + radius < len {
            add(&mut sum, source[i + radius], true);
        }
        if i > radius {
            add(&mut sum, source[i - radius - 1], false);
        }
        let count = ((i + radius + 1).min(len) - i.saturating_sub(radius)) as u32;
        out[i * stride] = sum
            .iter()
            .zip(SHIFTS)
            .fold(0, |acc, (total, shift)| acc | ((total / count) << shift));
    }
}
