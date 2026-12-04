use crate::font::GLYPHS;

struct Canvas<'a> {
    pixels: &'a mut [u32],
    w: usize,
    h: usize,
}

impl Canvas<'_> {
    fn rect(&mut self, x: usize, y: usize, width: usize, height: usize, gray: u8) {
        let color = u32::from(gray) * 0x010101;
        for row in y..(y + height).min(self.h) {
            let at = row * self.w;
            self.pixels[at + x.min(self.w)..at + (x + width).min(self.w)].fill(color);
        }
    }

    fn text(&mut self, text: &str, y: usize, scale: usize, gray: u8) {
        let left = self.w.saturating_sub(text.len() * 6 * scale) / 2;
        for (i, c) in text.bytes().enumerate() {
            for (row, bits) in GLYPHS[(c - b' ') as usize].iter().enumerate() {
                for col in 0..5 {
                    if bits & (16 >> col) != 0 {
                        self.rect(
                            left + (i * 6 + col) * scale,
                            y + row * scale,
                            scale,
                            scale,
                            gray,
                        );
                    }
                }
            }
        }
    }
}

fn signal(nits: f32, white: f32, pq: bool) -> u8 {
    let v = if pq {
        wm_color::pq_encode(nits)
    } else {
        let v = (nits / white).clamp(0., 1.);
        if v <= 0.0031308 {
            12.92 * v
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        }
    };
    (v * 255.).round() as u8
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub fn paint(pixels: &mut [u32], w: usize, h: usize, step: usize, values: [i32; 3], pq: bool) {
    pixels.fill(0);
    let mut c = Canvas { pixels, w, h };
    let scale = (w / 260).min(h / 130).clamp(1, 5);
    let label = match step {
        0 => format!("Paper white   {} nits", values[0]),
        1 => format!("Peak   {} nits", values[1]),
        _ => format!("Black level   {:.3} nits", values[2] as f32 / 1000.),
    };
    let ink = if pq {
        signal(values[0] as f32, 400., true)
    } else {
        180
    };
    c.text(&label, h / 12, scale, ink);
    let instruction = [
        "Pick comfortable paper white",
        "Find where the bright steps merge",
        "Mark the first visible step",
    ][step];
    c.text(instruction, h / 5, scale, ink);
    let x = w / 16;
    let width = w - 2 * x;
    let y = h / 3;
    let height = h / 4;
    let n = 9;
    for i in 0..n {
        let (left, right, nits, white) = match step {
            0 if i == 0 => (0, width / 2, values[0] as f32, 400.),
            0 => (
                width / 2 + (i - 1) * width / 16,
                width / 2 + i * width / 16,
                (i as f32 / 8.).powi(2) * 400.,
                400.,
            ),
            1 => (
                i * width / n,
                (i + 1) * width / n,
                values[1] as f32 * (0.8 + i as f32 * 0.05),
                (values[1] as f32 * 1.05).max(1200.),
            ),
            _ => {
                let first = (values[2] - 200).clamp(0, 600);
                if first + i as i32 * 50 == values[2] {
                    c.rect(
                        x + i * width / n,
                        y + height + scale,
                        (i + 1) * width / n - i * width / n,
                        scale,
                        ink,
                    );
                }
                (
                    i * width / n,
                    (i + 1) * width / n,
                    (first + i as i32 * 50) as f32 / 1000.,
                    values[0] as f32,
                )
            }
        };
        c.rect(x + left, y, right - left, height, signal(nits, white, pq));
    }
    if !pq {
        c.text("preview, needs HDR output", h * 2 / 3, scale, ink);
    }
    c.text("Left/Right adjust   Escape quit", h * 4 / 5, scale, ink);
    c.text(
        if step == 2 {
            "Return finish"
        } else {
            "Return next"
        },
        h * 9 / 10,
        scale,
        ink,
    );
}
