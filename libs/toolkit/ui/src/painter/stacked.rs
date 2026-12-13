use crate::{Painter, Rect, Rgba};
use stilra_raster::Color;

impl Painter<'_> {
    pub(crate) fn stacked_rows(
        &mut self,
        rows: [Rect; 3],
        radius: i32,
        spread: i32,
        ring: i32,
        color: Rgba,
    ) {
        let rows = rows.map(|row| {
            if row.is_empty() {
                row
            } else {
                row.inset(-spread).scaled(self.scale)
            }
        });
        let bounds = rows.into_iter().fold(Rect::default(), Rect::union);

        if bounds.is_empty() || !self.clip.scaled(self.scale).intersects(bounds) {
            return;
        }

        let local = rows.map(|row| row.offset(-bounds.x, -bounds.y));
        let radius = self.scale.physical(radius + spread);
        let ring = self.scale.physical(ring);
        let mask = self.shapes.stacked(local, bounds, radius, ring);
        self.canvas
            .composite(&mask, bounds.x, bounds.y, Color::from(color));
    }
}
