use crate::{Canvas, Color, Rect};

impl Canvas<'_> {
    /// Source-over of tightly packed premultiplied ARGB pixels with their top-left
    /// corner at `(x, y)`, one pixel per canvas pixel and no resampling.
    pub fn draw_premultiplied(
        &mut self,
        source: &[u32],
        source_width: usize,
        source_height: usize,
        x: i32,
        y: i32,
    ) {
        if source_width == 0 || source_height == 0 {
            return;
        }

        assert!(source.len() >= source_width * source_height);
        let area = Rect::new(x, y, source_width as u32, source_height as u32);
        let clip = self.clip.intersect(area);

        if clip.width == 0 {
            return;
        }

        for row in clip.y..clip.y + clip.height as i32 {
            let source_start = (row - y) as usize * source_width + (clip.x - x) as usize;
            let canvas_start = self.pixel_index(clip.x, row);
            let width = clip.width as usize;
            let from = &source[source_start..source_start + width];
            let to = &mut self.pixels[canvas_start..canvas_start + width];

            for (&color, destination) in from.iter().zip(to) {
                match color >> 24 {
                    0 => {}
                    255 => *destination = color,
                    _ => Color(color).over(destination, 255),
                }
            }
        }
    }
}
