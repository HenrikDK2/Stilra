use super::{Brush, Button, SettingsTile};
use crate::{IconKind, Rect, interact::State};

/// Horizontal level bar, filled from the left. A drag maps pointer positions
/// to a percentage with [`Slider::percent_at`].
///
/// ```text
/// use stilra_ui_controls::Rect;
/// use stilra_ui_controls::widgets::Slider;
///
/// let track = Rect::new(10, 0, 200, 3);
/// assert_eq!(Slider::percent_at(track, 110), 50);
/// assert_eq!(Slider::percent_at(track, 400), 100);
/// assert_eq!(Slider::new(track, 25u8).filled().width, 50);
/// assert_eq!(Slider::new(track, 50u8).knob(12).knob_rect().unwrap().x, 104);
/// let volume = Slider::control(track, stilra_ui_controls::IconKind::VolumeHigh, 0, Some(50));
/// assert!(volume.knob_rect().is_some());
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Slider {
    track: Rect,
    basis_points: u16,
    knob: i32,
    focused: bool,
    controls: Option<Controls>,
    tint: Option<[f32; 3]>,
}

#[derive(Clone, Copy, Debug)]
struct Controls {
    area: Rect,
    icon: IconKind,
    slot: usize,
    available: bool,
    hovered: bool,
    expander: Option<(f32, usize)>,
}

impl Slider {
    pub fn new(track: Rect, percent: impl Into<u16>) -> Self {
        Self {
            track,
            basis_points: percent.into().min(100) * 100,
            knob: 0,
            focused: false,
            controls: None,
            tint: None,
        }
    }

    /// A continuous position, for timelines where one percent can span minutes.
    pub fn fraction(track: Rect, fraction: f64) -> Self {
        Self {
            basis_points: (fraction.clamp(0., 1.) * 10_000.).round() as u16,
            ..Self::new(track, 0u8)
        }
    }

    /// Settings slider with an icon button and an optional detail expander.
    pub fn control(area: Rect, icon: IconKind, slot: usize, level: Option<u16>) -> Self {
        Self {
            controls: Some(Controls {
                area,
                icon,
                slot,
                available: level.is_some(),
                hovered: false,
                expander: None,
            }),
            ..Self::new(Self::control_track(area, false), level.unwrap_or_default()).knob(16)
        }
    }

    pub fn expander(mut self, open: impl Into<f32>, slot: usize) -> Self {
        if let Some(controls) = &mut self.controls {
            controls.expander = Some((open.into(), slot));
            self.track = Self::control_track(controls.area, true);
        }

        self
    }

    pub fn interaction(mut self, state: State) -> Self {
        self.focused = state.focus;

        if let Some(controls) = &mut self.controls {
            controls.hovered = state.hover;
        }

        self
    }

    /// Tint for the leading button, the expander and the slider knob.
    pub fn pointer_tint(mut self, icon: f32, expander: f32, track: f32) -> Self {
        self.tint = Some([icon, expander, track]);
        self
    }

    /// Track bounds for settings slider input handling.
    pub fn control_track(area: Rect, expander: bool) -> Rect {
        const LEFT: i32 = 44;
        const RIGHT: i32 = 14;

        let trailing = if expander {
            SettingsTile::CHEVRON_WIDTH
        } else {
            0
        };

        Rect::new(
            area.x + LEFT,
            area.center().1 - 3,
            (area.width - LEFT - RIGHT - trailing).max(0),
            6,
        )
    }

    /// Percentage under pointer column `x`, clamped to 0..=100.
    pub fn percent_at(track: Rect, x: i32) -> u8 {
        if track.width <= 0 {
            return 0;
        }

        let offset = x.saturating_sub(track.x).clamp(0, track.width);

        ((i64::from(offset) * 100 + i64::from(track.width) / 2) / i64::from(track.width)) as u8
    }

    /// The part of the track covered by the level.
    pub fn filled(&self) -> Rect {
        Rect::new(
            self.track.x,
            self.track.y,
            (i64::from(self.track.width) * i64::from(self.basis_points) / 10_000) as i32,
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
        (self.knob > 0 && self.controls.is_none_or(|controls| controls.available)).then(|| {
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
        if let Some(controls) = self.controls {
            self.paint_control(brush, controls);
        } else {
            self.paint_track(brush);
        }
    }

    fn paint_track(&self, brush: &mut Brush) {
        let radius = self.track.height / 2;

        brush.painter.fill(self.track, radius, brush.theme.track);
        brush
            .painter
            .fill(self.filled(), radius, brush.theme.accent);

        if let Some(knob) = self.knob_rect() {
            brush.painter.fill(knob, self.knob / 2, brush.theme.text1);

            if let Some(tint) = self.tint {
                brush.tint(knob, self.knob / 2, brush.theme.accent, tint[2]);
            }

            if self.focused {
                brush
                    .painter
                    .focus_ring_gap(knob, self.knob / 2, 2, brush.theme);
            }
        }
    }

    fn paint_control(&self, brush: &mut Brush, controls: Controls) {
        const SIZE: i32 = 32;
        let area = controls.area;
        let top = area.center().1 - SIZE / 2;
        let button = Rect::new(area.x + 4, top, SIZE, SIZE);
        let icon = Button::icon(button, controls.icon, controls.slot);
        self.tint
            .map_or(icon, |tint| icon.pointer_tint(tint[0]))
            .paint(
                brush,
                State {
                    hover: controls.hovered,
                    ..State::default()
                },
            );

        if controls.available {
            self.paint_track(brush);
        } else if self.focused {
            brush
                .painter
                .focus_ring_gap(button, SIZE / 2, 2, brush.theme);
        }

        if let Some((open, slot)) = controls.expander {
            let rect = SettingsTile::chevron(area);

            let icon = IconKind::disclosure_chevron(open);
            let fill = brush.theme.card.lerp(brush.theme.soft, open);

            brush.painter.fill(rect, SIZE / 2, fill);

            if let Some(tint) = self.tint {
                brush.tint(rect, SIZE / 2, brush.theme.hover, tint[1]);
            }

            brush.painter.glyph(slot, icon, rect, 14, brush.theme.text1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_track_and_non_positive_width_do_not_panic() {
        let track = Slider::control_track(Rect::new(0, 0, 10, 32), true);
        assert_eq!(track.width, 0);
        assert_eq!(Slider::percent_at(track, 5), 0);
        assert_eq!(Slider::percent_at(Rect::new(0, 0, -10, 6), 5), 0);
        assert_eq!(Slider::percent_at(Rect::new(10, 0, 100, 6), 60), 50);
    }

    #[test]
    fn handle_centres_round_trip_to_the_drawn_percentage() {
        let track = Rect::new(18, 0, 294, 8);
        for value in 0..=100u8 {
            let knob = Slider::new(track, value).knob(16).knob_rect().unwrap();
            assert_eq!(Slider::percent_at(track, knob.x + 8), value);
        }
    }
}
