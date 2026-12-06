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
        self.draw_argb(
            source,
            Rect::new(x, y, source_width as u32, source_height as u32),
            |color, destination| match color >> 24 {
                0 => {}
                255 => *destination = color,
                _ => Color(color).over(destination, 255),
            },
        );
    }

    /// Blend one ink color through the alpha channel of an ARGB raster.
    ///
    /// ```ignore
    /// canvas.draw_alpha(&pixels, Rect::new(0, 0, 20, 20), ink);
    /// ```
    pub fn draw_alpha(&mut self, source: &[u32], area: Rect, ink: Color) {
        self.draw_argb(source, area, |pixel, destination| {
            let coverage = (pixel >> 24) as u8;

            if coverage != 0 {
                ink.over(destination, coverage);
            }
        });
    }

    fn draw_argb(&mut self, source: &[u32], area: Rect, mut blend: impl FnMut(u32, &mut u32)) {
        let source_width = area.width as usize;
        let source_height = area.height as usize;

        if source_width == 0 || source_height == 0 {
            return;
        }

        assert!(source.len() >= source_width * source_height);
        let clip = self.clip.intersect(area);

        if clip.width == 0 {
            return;
        }

        for row in clip.y..clip.y + clip.height as i32 {
            let source_start = (row - area.y) as usize * source_width + (clip.x - area.x) as usize;
            let canvas_start = self.pixel_index(clip.x, row);
            let width = clip.width as usize;
            let from = &source[source_start..source_start + width];
            let to = &mut self.pixels[canvas_start..canvas_start + width];

            for (&color, destination) in from.iter().zip(to) {
                blend(color, destination);
            }
        }
    }
}
