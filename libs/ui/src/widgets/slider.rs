use super::Brush;
use crate::Rect;

/// Horizontal level bar, filled from the left. A drag maps pointer positions
/// to a percentage with [`Slider::percent_at`].
///
/// ```
/// use stilra_ui::Rect;
/// use stilra_ui::widgets::Slider;
///
/// let track = Rect::new(10, 0, 200, 3);
/// assert_eq!(Slider::percent_at(track, 110), 50);
/// assert_eq!(Slider::percent_at(track, 400), 100);
/// assert_eq!(Slider::new(track, 25u8).filled().width, 50);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Slider {
    track: Rect,
    percent: u16,
}

impl Slider {
    pub fn new(track: Rect, percent: impl Into<u16>) -> Self {
        Self {
            track,
            percent: percent.into().min(100),
        }
    }

    /// Percentage under pointer column `x`, clamped to 0..=100.
    pub fn percent_at(track: Rect, x: i32) -> u8 {
        let offset = (x - track.x).clamp(0, track.width);

        (offset * 100 / track.width.max(1)) as u8
    }

    /// The part of the track covered by the level.
    pub fn filled(&self) -> Rect {
        Rect::new(
            self.track.x,
            self.track.y,
            self.track.width * i32::from(self.percent) / 100,
            self.track.height,
        )
    }

    pub fn paint(&self, brush: &mut Brush) {
        let radius = self.track.height / 2;

        brush.painter.fill(self.track, radius, brush.theme.track);
        brush
            .painter
            .fill(self.filled(), radius, brush.theme.accent);
    }
}
