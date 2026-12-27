use super::{Brush, Button, Slider};
use crate::{IconKind, Rect, interact::State, text::Style};

/// Level control row: optional mute glyph and name, a slider and a percent reading.
///
/// ```ignore
/// LevelRow::new(track, 40, 14)
///     .mute(glyph_area, IconKind::VolumeHigh, 300, 0.0)
///     .name("Speakers", name_area, Style::new(14, 400))
///     .reading_right(40, reading_area, Style::new(12, 400))
///     .paint(brush);
/// ```
pub struct LevelRow<'a> {
    slider: Slider,
    track_tint: f32,
    mute: Option<(Rect, IconKind, usize, f32)>,
    name: Option<(&'a str, Rect, Style)>,
    reading: Option<(u16, Rect, Style, bool)>,
    quiet: bool,
}

impl<'a> LevelRow<'a> {
    pub fn new(track: Rect, percent: impl Into<u16>, knob: i32) -> Self {
        Self {
            slider: Slider::new(track, percent).knob(knob),
            track_tint: 0.0,
            mute: None,
            name: None,
            reading: None,
            quiet: false,
        }
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.slider = self.slider.focused(focused);
        self
    }

    pub fn track_tint(mut self, tint: f32) -> Self {
        self.track_tint = tint;
        self
    }

    /// Mute glyph on a stable cache `slot`, with its pointer `tint`.
    pub fn mute(mut self, area: Rect, icon: IconKind, slot: usize, tint: f32) -> Self {
        self.mute = Some((area, icon, slot, tint));
        self
    }

    pub fn name(mut self, label: &'a str, area: Rect, style: Style) -> Self {
        self.name = Some((label, area, style));
        self
    }

    /// Dims the name of a source that makes no sound now; its level still works.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    /// Percent text right-aligned in `area`.
    pub fn reading_right(
        mut self,
        percent: impl Into<u16>,
        area: Rect,
        style: impl Into<Style>,
    ) -> Self {
        self.reading = Some((percent.into(), area, style.into(), true));
        self
    }

    /// Percent text centred in `area`.
    pub fn reading(mut self, percent: impl Into<u16>, area: Rect, style: impl Into<Style>) -> Self {
        self.reading = Some((percent.into(), area, style.into(), false));
        self
    }

    pub fn paint(&self, brush: &mut Brush) {
        let theme = brush.theme;

        if let Some((area, icon, slot, tint)) = self.mute {
            Button::glyph(area, icon, slot, 14)
                .pointer_tint(tint)
                .paint(brush, State::default());
        }

        if let Some((label, area, style)) = self.name {
            let color = if self.quiet { theme.text3 } else { theme.text1 };
            brush.label_left(label, style, area, color);
        }

        self.slider
            .pointer_tint(0., 0., self.track_tint)
            .paint(brush);

        if let Some((percent, area, style, right)) = self.reading {
            let text = format!("{percent}%");

            if right {
                brush.label_right(&text, style, area, theme.text2);
            } else {
                brush.label(&text, style, area, theme.text2);
            }
        }
    }
}
