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
/// assert_eq!(Slider::new(track, 50u8).knob(12).knob_rect().unwrap().x, 104);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Slider {
    track: Rect,
    percent: u16,
    knob: i32,
    focused: bool,
}

impl Slider {
    pub fn new(track: Rect, percent: impl Into<u16>) -> Self {
        Self {
            track,
            percent: percent.into().min(100),
            knob: 0,
            focused: false,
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

    /// Adds a round handle of `diameter` pixels at the end of the filled part.
    pub fn knob(mut self, diameter: i32) -> Self {
        self.knob = diameter;
        self
    }

    /// Shows the theme focus ring around the handle when it has keyboard focus.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// The handle square, when a knob is set.
    pub fn knob_rect(&self) -> Option<Rect> {
        (self.knob > 0).then(|| {
            let filled = self.filled();

            Rect::new(
                filled.x + filled.width - self.knob / 2,
                self.track.y + (self.track.height - self.knob) / 2,
                self.knob,
                self.knob,
            )
        })
    }

    pub fn paint(&self, brush: &mut Brush) {
        let radius = self.track.height / 2;

        brush.painter.fill(self.track, radius, brush.theme.track);
        brush
            .painter
            .fill(self.filled(), radius, brush.theme.accent);

        if let Some(knob) = self.knob_rect() {
            brush.painter.fill(knob, self.knob / 2, brush.theme.text1);

            if self.focused {
                brush
                    .painter
                    .focus_ring_gap(knob, self.knob / 2, 2, brush.theme);
            }
        }
    }
}
