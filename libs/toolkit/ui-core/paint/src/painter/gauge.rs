use super::Painter;
use crate::{Rect, Rgba};
use stilra_raster::Color;

impl Painter<'_> {
    /// Circular gauge in the square `rect`: a `track` ring with `percent`
    /// (0..=100) of it drawn over in `fill`, clockwise from the top.
    ///
    /// ```text
    /// use stilra_ui_core_paint::{Painter, Rect, Rgba, Shapes};
    ///
    /// let mut shapes = Shapes::default();
    /// let mut pixels = vec![0; 32 * 32];
    /// let mut painter = Painter::new(&mut pixels, (32, 32), 1, &mut shapes);
    /// let track = Rgba::opaque(0x40, 0x40, 0x40);
    /// let fill = Rgba::opaque(0xe8, 0x93, 0x0c);
    /// painter.gauge(Rect::new(2, 2, 28, 28), 2, 60, track, fill);
    /// assert_ne!(pixels[3 * 32 + 16], 0);
    /// ```
    pub fn gauge(&mut self, rect: Rect, width: i32, percent: u16, track: Rgba, fill: Rgba) {
        self.ring(rect, rect.width / 2, width, track);

        if percent == 0 || fill.alpha == 0 {
            return;
        }

        let rect = rect.scaled(self.scale);
        let mask = self
            .shapes
            .arc(rect.width, self.scale.physical(width), percent.min(100));

        self.canvas
            .composite(&mask, rect.x, rect.y, Color::from(fill));
    }
}
