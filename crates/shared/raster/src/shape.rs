use crate::{Canvas, Color, Path, Rect};
impl Path {
    /// Append clockwise outline. Radii start at top left and run clockwise.
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: [f32; 4]) {
        if w <= 0. || h <= 0. {
            return;
        }
        let [a, b, c, d] = r.map(|v| v.max(0.));
        let scale = 1f32
            .min(w / (a + b))
            .min(w / (c + d))
            .min(h / (a + d))
            .min(h / (b + c));
        let [a, b, c, d] = [a, b, c, d].map(|v| v * scale);
        let k = 0.5522848;
        let u = x + w;
        let v = y + h;
        self.move_to(x + a, y);
        self.line_to(u - b, y);
        self.cubic_to(u - b + k * b, y, u, y + b - k * b, u, y + b);
        self.line_to(u, v - c);
        self.cubic_to(u, v - c + k * c, u - c + k * c, v, u - c, v);
        self.line_to(x + d, v);
        self.cubic_to(x + d - k * d, v, x, v - d + k * d, x, v - d);
        self.line_to(x, y + a);
        self.cubic_to(x, y + a - k * a, x + a - k * a, y, x + a, y);
        self.close();
    }

    pub fn circle(&mut self, x: f32, y: f32, r: f32) {
        self.rounded_rect(x - r, y - r, 2. * r, 2. * r, [r; 4]);
    }
}

impl Canvas<'_> {
    /// One-pixel horizontal or vertical line, starting on the pixel grid.
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    pub fn hairline(&mut self, x: i32, y: i32, length: u32, vertical: bool, color: Color) {
        let (w, h) = if vertical { (1, length) } else { (length, 1) };
        let r = self.clip.intersect(Rect::new(x, y, w, h));
        for y in r.y..r.y + r.height as i32 {
            for x in r.x..r.x + r.width as i32 {
                color.over(&mut self.pixels[y as usize * self.stride + x as usize], 255);
            }
        }
    }
}
