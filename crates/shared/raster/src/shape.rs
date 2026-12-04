use crate::{Canvas, Color, Path, Rect};

/// Control handle length of a cubic Bézier quarter circle, as a fraction of the radius.
const QUARTER_CIRCLE_HANDLE: f32 = 0.5522848;

impl Path {
    /// Append clockwise outline. Radii start at top left and run clockwise.
    pub fn rounded_rect(&mut self, x: f32, y: f32, width: f32, height: f32, radii: [f32; 4]) {
        if width <= 0. || height <= 0. {
            return;
        }

        // Shrink all radii by the same factor until adjacent corners fit on every side.
        let [top_left, top_right, bottom_right, bottom_left] = radii.map(|radius| radius.max(0.));
        let scale = 1f32
            .min(width / (top_left + top_right))
            .min(width / (bottom_right + bottom_left))
            .min(height / (top_left + bottom_left))
            .min(height / (top_right + bottom_right));
        let [top_left, top_right, bottom_right, bottom_left] =
            [top_left, top_right, bottom_right, bottom_left].map(|radius| radius * scale);

        let top_left_handle = QUARTER_CIRCLE_HANDLE * top_left;
        let top_right_handle = QUARTER_CIRCLE_HANDLE * top_right;
        let bottom_right_handle = QUARTER_CIRCLE_HANDLE * bottom_right;
        let bottom_left_handle = QUARTER_CIRCLE_HANDLE * bottom_left;
        let right = x + width;
        let bottom = y + height;

        self.move_to(x + top_left, y);
        self.line_to(right - top_right, y);
        self.cubic_to(
            right - top_right + top_right_handle,
            y,
            right,
            y + top_right - top_right_handle,
            right,
            y + top_right,
        );
        self.line_to(right, bottom - bottom_right);
        self.cubic_to(
            right,
            bottom - bottom_right + bottom_right_handle,
            right - bottom_right + bottom_right_handle,
            bottom,
            right - bottom_right,
            bottom,
        );
        self.line_to(x + bottom_left, bottom);
        self.cubic_to(
            x + bottom_left - bottom_left_handle,
            bottom,
            x,
            bottom - bottom_left + bottom_left_handle,
            x,
            bottom - bottom_left,
        );
        self.line_to(x, y + top_left);
        self.cubic_to(
            x,
            y + top_left - top_left_handle,
            x + top_left - top_left_handle,
            y,
            x + top_left,
            y,
        );
        self.close();
    }

    pub fn circle(&mut self, x: f32, y: f32, radius: f32) {
        self.rounded_rect(
            x - radius,
            y - radius,
            2. * radius,
            2. * radius,
            [radius; 4],
        );
    }
}

impl Canvas<'_> {
    /// One-pixel horizontal or vertical line, starting on the pixel grid.
    pub fn hairline(&mut self, x: i32, y: i32, length: u32, vertical: bool, color: Color) {
        let (width, height) = if vertical { (1, length) } else { (length, 1) };
        let area = self.clip.intersect(Rect::new(x, y, width, height));

        for pixel_y in area.y..area.y + area.height as i32 {
            for pixel_x in area.x..area.x + area.width as i32 {
                let index = pixel_y as usize * self.stride + pixel_x as usize;
                color.over(&mut self.pixels[index], 255);
            }
        }
    }
}
